// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of
//! `aps.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event — event history holds
//! the management calls of every service whether or not a trail exists — which makes the
//! recording a property of SERVING a call and not of any one operation. So it is not
//! written per handler: the shared wrapper ([`service_common::audited_operation`]) is handed
//! the deserialized input before the handler runs, the handler's own `Result` after, and the
//! rendered response last, and this module is only what THIS service contributes to each
//! record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was served in and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * what its records carry for a blob member
//!   ([`AuditedService::recorded_blob_form`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, which this model states itself ([`records_read_only`]).
//!
//! Every request this service claims for a modelled operation reaches [`audited_table`],
//! because that is the routing table its definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`]) — the table the response
//! envelope in front of each operation (`super::ApsResponse`) resolves the operation it
//! fronts from, and the table the router itself resolves one from. So no such request can be
//! served by a path that records nothing, the one operation served off its own input binding
//! (`super::ListScrapersFromQuery`) included: that gate is served INSIDE this table, around
//! the audited call, so its record reports the operation's own input and outcome.
//!
//! The DATA plane this service also serves — a workspace's announced Prometheus HTTP API —
//! names no modelled operation and is resolved from the URI in
//! `Service::override_operation` instead: a call on the CONTENTS of a workspace is not a
//! management event, so nothing is recorded in event history for one.
//!
//! Two kinds of answer are deliberately NOT records. A call this emulator has not
//! implemented answers 501 and the wrapper drops it, because event history is the record of
//! the calls an account's APIs actually served. And a request refused BEFORE it was
//! dispatched — a member outside a modelled constraint, which the framework's own sequence
//! answers ahead of the handler — has no typed call for the wrapper to build a record from,
//! exactly as it has none in every other service of this tree that routes through an audited
//! table.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    ManagementEventLog, RecordedBlobForm, RecordedSession, ServedApiCall,
};
use smithy_server_runtime::{
    Operation, OperationContext, OperationRoutingTable, PreDispatchProtocol,
};

/// The `eventSource` every record of this service carries: this service's endpoint prefix
/// (`smithy_query(query="service_info")` -> `endpointPrefix`/`sigv4Name`/`arnNamespace`:
/// `aps`) in the `<prefix>.amazonaws.com` form CloudTrail stamps on every event.
///
/// Not read off the service shape's `cloudTrailEventSource`: this model ships that member
/// unresolved (`smithy_query(query="service_info")` reports a build placeholder for it), so
/// the Region-independent prefix the rest of the model agrees on is what names the source.
pub const EVENT_SOURCE: &str = "aps.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all — no shape
/// or member of it carries the trait — so nothing a request carries is withheld from its
/// record.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// Whether the record of a call to `operation` reports it as having only REPORTED state —
/// the event's `readOnly`, which is what a lookup can filter on.
///
/// MODEL-DERIVED: an operation's `@readonly` trait is the one statement of this, and it is
/// not the same as the operation's name reading like a read. The test below holds this list
/// to the model, so the two cannot drift.
pub(crate) fn records_read_only(operation: &str) -> bool {
    matches!(
        operation,
        "DescribeAlertManagerDefinition"
            | "DescribeAnomalyDetector"
            | "DescribeLoggingConfiguration"
            | "DescribeQueryLoggingConfiguration"
            | "DescribeResourcePolicy"
            | "DescribeRuleGroupsNamespace"
            | "DescribeScraper"
            | "DescribeScraperLoggingConfiguration"
            | "DescribeWorkspace"
            | "DescribeWorkspaceConfiguration"
            | "GetDefaultScraperConfiguration"
            | "ListAnomalyDetectors"
            | "ListRuleGroupsNamespaces"
            | "ListScrapers"
            | "ListTagsForResource"
            | "ListWorkspaces"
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
/// whose errors resolve their shape from the `x-amzn-errortype` header. The media type is
/// the one the serializer produces, which the response envelope in front of every operation
/// then re-announces as this service's own (`super::announced`) — so a refusal raised ahead
/// of a handler reads exactly as it did before.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: crate::state::JSON_CONTENT_TYPE,
    errortype_header: true,
};

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct ApsAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ApsAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for ApsAudit<Eng> {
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
        // this service reads it: a workspace is one account's in one Region, so a record
        // belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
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

    fn recorded_blob_form(&self) -> RecordedBlobForm {
        // Every blob this API declares is a PARAMETER of the call rather than the contents
        // of a resource — the alert manager definition and the rules file a namespace holds,
        // each a document the caller writes — and this service's `restJson1` requests carry
        // one as base64 text in the body. A record reports the document the request carried,
        // so it carries that same text: a reader of event history decodes it to read the
        // definition the call was made with.
        RecordedBlobForm::Base64
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// Serve one operation of this service audited, as a call of the kind the model's own
/// `@readonly` trait makes it ([`records_read_only`]).
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(<crate::ops::$module::$operation<Eng> as Operation>::NAME),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists — the
/// ones this emulator has not implemented included: a stub answers 501 and the wrapper
/// records nothing for it, so an operation implemented later is auditable the moment it
/// serves a call rather than when someone remembers to add it.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(ApsAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        create_alert_manager_definition::CreateAlertManagerDefinition,
        create_anomaly_detector::CreateAnomalyDetector,
        create_logging_configuration::CreateLoggingConfiguration,
        create_query_logging_configuration::CreateQueryLoggingConfiguration,
        create_rule_groups_namespace::CreateRuleGroupsNamespace,
        create_scraper::CreateScraper,
        create_workspace::CreateWorkspace,
        delete_alert_manager_definition::DeleteAlertManagerDefinition,
        delete_anomaly_detector::DeleteAnomalyDetector,
        delete_logging_configuration::DeleteLoggingConfiguration,
        delete_query_logging_configuration::DeleteQueryLoggingConfiguration,
        delete_resource_policy::DeleteResourcePolicy,
        delete_rule_groups_namespace::DeleteRuleGroupsNamespace,
        delete_scraper::DeleteScraper,
        delete_scraper_logging_configuration::DeleteScraperLoggingConfiguration,
        delete_workspace::DeleteWorkspace,
        describe_alert_manager_definition::DescribeAlertManagerDefinition,
        describe_anomaly_detector::DescribeAnomalyDetector,
        describe_logging_configuration::DescribeLoggingConfiguration,
        describe_query_logging_configuration::DescribeQueryLoggingConfiguration,
        describe_resource_policy::DescribeResourcePolicy,
        describe_rule_groups_namespace::DescribeRuleGroupsNamespace,
        describe_scraper::DescribeScraper,
        describe_scraper_logging_configuration::DescribeScraperLoggingConfiguration,
        describe_workspace::DescribeWorkspace,
        describe_workspace_configuration::DescribeWorkspaceConfiguration,
        get_default_scraper_configuration::GetDefaultScraperConfiguration,
        list_anomaly_detectors::ListAnomalyDetectors,
        list_rule_groups_namespaces::ListRuleGroupsNamespaces,
        list_tags_for_resource::ListTagsForResource,
        list_workspaces::ListWorkspaces,
        put_alert_manager_definition::PutAlertManagerDefinition,
        put_anomaly_detector::PutAnomalyDetector,
        put_resource_policy::PutResourcePolicy,
        put_rule_groups_namespace::PutRuleGroupsNamespace,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_logging_configuration::UpdateLoggingConfiguration,
        update_query_logging_configuration::UpdateQueryLoggingConfiguration,
        update_scraper::UpdateScraper,
        update_scraper_logging_configuration::UpdateScraperLoggingConfiguration,
        update_workspace_alias::UpdateWorkspaceAlias,
        update_workspace_configuration::UpdateWorkspaceConfiguration,
    );
    // `ListScrapers` is the one operation the framework's own walk cannot serve: it cannot
    // read that operation's `@httpQueryParams` map of value LISTS (see
    // `crate::ops::list_scrapers::input_from_query`). Its gate binds the input itself and
    // drives the sequence by hand, so it is served INSIDE the audited call rather than
    // around it — the record then reports the operation's own input and outcome exactly as
    // every other row's does.
    table.serve_behind(
        crate::ops::list_scrapers::ListScrapers::new(Arc::clone(engine)),
        call_kind(<crate::ops::list_scrapers::ListScrapers<Eng> as Operation>::NAME),
        |audited, _pre_dispatch| super::ListScrapersFromQuery::new(audited),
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
        "/smithy-model/com-amazonaws-amp-amazonprometheusservice.json"
    );

    /// The trait the model marks an operation that only REPORTS state with.
    const READONLY_TRAIT: &str = "smithy.api#readonly";

    /// The trait the model marks a shape whose values are secret with.
    const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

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
}
