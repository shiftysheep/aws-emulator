// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of
//! `eks.amazonaws.com`, recorded in the account's event history where CloudTrail's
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
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request ([`records_read_only`]);
//! * what its records carry for a call this API REFUSED: a refusal of this surface is a
//!   document its clients read the failure out of, so the record carries that document as
//!   the call's `responseElements` and states the refusal's text there rather than a second
//!   time as the event's `errorMessage` ([`EksAudit::recorded_answer`], [`EksAudit::record`]);
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]).
//!
//! Every request this service claims for a modelled operation reaches [`audited_table`],
//! because that is the routing table its definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`]) — the table the pre-dispatch
//! sequence in front of every operation (`super::request_pipeline`) hands the request to, and
//! the table the router itself resolves one from. So no such request can be served by a path
//! that records nothing.
//!
//! The Kubernetes API a cluster publishes and the two documents its OIDC provider serves name
//! no modelled operation at all, so nothing is recorded in event history for one: a request on
//! the CONTENTS of a cluster is not a management call of this account's EKS API.
//!
//! Two kinds of answer are deliberately NOT records. A call this emulator has not implemented
//! answers 501 and the wrapper drops it, because event history is the record of the calls an
//! account's APIs actually served. And a request refused BEFORE it was dispatched — a member
//! outside a modelled constraint, which the framework's own sequence answers ahead of the
//! handler, and the refusals this service's own pre-dispatch sequence words — reaches no typed
//! call, so the wrapper that builds a record FROM one never sees it. Such a refusal is
//! recordable: the layer that worded it knows the operation, the kind of call and the code and
//! sentence the caller was answered with, which is what
//! [`service_common::audited_operation::hold_refused_before_dispatch`] takes. Wiring that hook
//! into [`super::request_pipeline`] belongs to its own change rather than to this one, which is
//! the recording of the calls that REACHED an operation; until then a reader should expect
//! event history here to hold those.

use std::sync::Arc;

use serde_json::{Map, Value};
use service_common::audited_operation::{AuditedService, AuditedTable, CallKind, RecordedAnswer};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{
    Operation, OperationContext, OperationRoutingTable, PreDispatchProtocol,
};

/// The `eventSource` every record of this service carries, as the model states it
/// (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource`:
/// `eks.amazonaws.com`) — which is also this service's endpoint prefix in the
/// `<prefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "eks.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all — no shape
/// or member of it carries the trait — so nothing a request carries is withheld from its
/// record. The test below holds that to the model, so a member the model later marks secret
/// fails here rather than being recorded.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The member a refusal of this API states its text in, on every fault shape this model
/// declares (`ResourceNotFoundException$message`, `InvalidParameterException$message`, …).
const MESSAGE_MEMBER: &str = "message";

/// The operations of this surface that only REPORT state and change none of it, in the one
/// of its two forms the model does not state for itself: every other reporting operation is
/// identified by the REQUEST METHOD the model binds it to ([`records_read_only`]).
///
/// Both of these read: `DescribeIdentityProviderConfig` answers one identity provider
/// configuration of a cluster and `ListInsights` enumerates a cluster's insights. Each is
/// bound to `POST` because what it reads is named in the request BODY — a structure for the
/// first, a filter for the second — rather than in the path, which is a property of this
/// API's HTTP binding and not of what the call does.
const REPORTING_WITHOUT_A_READ_METHOD: &[&str] =
    &["DescribeIdentityProviderConfig", "ListInsights"];

/// Whether the record of a call to `operation` reports it as having only REPORTED state —
/// the event's `readOnly`, which is what a lookup can filter on.
///
/// This model declares no `@readonly` trait on any operation (the trait occurs nowhere in
/// `smithy-model/com-amazonaws-eks-awswesleyfrontend.json`), so the statement of it is this
/// REST API's own HTTP binding: an operation the model binds to `GET` reads, and one bound to
/// `POST` or `DELETE` creates, changes or removes something the account then holds — with the
/// two reads this API binds to `POST` named once, in [`REPORTING_WITHOUT_A_READ_METHOD`]. The
/// test below holds the whole list to the model's own bindings, so the two cannot drift.
pub(crate) fn records_read_only(operation: &str) -> bool {
    REPORTING_WITHOUT_A_READ_METHOD.contains(&operation)
        || matches!(
            operation,
            "DescribeAccessEntry"
            | "DescribeAddon"
            | "DescribeAddonConfiguration"
            | "DescribeAddonVersions"
            | "DescribeCapability"
            | "DescribeCertificateAuthority"
            | "DescribeCluster"
            | "DescribeClusterVersions"
            | "DescribeEksAnywhereSubscription"
            | "DescribeFargateProfile"
            | "DescribeInsight"
            | "DescribeInsightsRefresh"
            | "DescribeNodegroup"
            | "DescribePodIdentityAssociation"
            | "DescribeUpdate"
            | "ListAccessEntries"
            | "ListAccessPolicies"
            | "ListAddons"
            | "ListAssociatedAccessPolicies"
            | "ListCapabilities"
            | "ListCertificateAuthorities"
            | "ListClusters"
            | "ListEksAnywhereSubscriptions"
            | "ListFargateProfiles"
            | "ListIdentityProviderConfigs"
            | "ListNodegroups"
            | "ListPodIdentityAssociations"
            | "ListTagsForResource"
            | "ListUpdates"
        )
}

/// The kind the shared table serves one operation as: what [`records_read_only`] makes of it.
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
/// generated per-operation shim passes, named as the other restJson1 recorders of this tree
/// name it.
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
pub struct EksAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> EksAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for EksAudit<Eng> {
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
        // What this API's own records hold of the call, which is everything the shared
        // wrapper built except the refusal's TEXT: this control plane hands CloudTrail the
        // document its refusal answered ([`Self::recorded_answer`]), which already states
        // that text, so the record states it once rather than twice.
        let call = refusal_text_reported_once(call);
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
        // this service reads it: a cluster is one account's in one Region, so a record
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

    fn recorded_answer(&self, answer: RecordedAnswer<'_>) -> Option<Value> {
        if let Some(refused) = answer.refused_with {
            // A failure of this API is answered as a DOCUMENT its clients read the refusal
            // out of — the fault shape's own identity members beside its `message` — and
            // what the call ANSWERED is what `responseElements` reports, so a refused call
            // records that very document, whichever kind of call it was.
            let mut document = refused.detail();
            document.insert(
                MESSAGE_MEMBER.to_string(),
                Value::String(refused.error_message.to_string()),
            );
            return Some(Value::Object(document));
        }
        // A call whose answer carries no content at all — the two tag mutations, whose
        // output structures declare no member — answered nothing to report, so the record
        // carries no `responseElements` rather than an empty document.
        answer
            .answered
            .filter(|answered| !answered.as_object().is_some_and(Map::is_empty))
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// `call` with the refusal's text stated ONCE: in the document the refusal answered, which
/// this API's records carry as the call's `responseElements`, and not a second time as the
/// event's `errorMessage`.
///
/// The classification stays as it was — a refused call still records the fault shape's name
/// as its `errorCode`, which is what a reader filtering event history for failures keys on.
/// Only the duplicate sentence goes: a reader of such a record reads the refusal out of the
/// document the call answered, and an event stating it in both places would report this API
/// as answering it twice.
///
/// A call that was SERVED carries neither member and is left exactly as it is.
fn refusal_text_reported_once(mut call: ServedApiCall) -> ServedApiCall {
    if call.error_code.is_some() {
        call.error_message = None;
    }
    call
}

/// Serve one `crate::ops::<module>::<Operation>` per line audited, as the call kind this
/// API's own HTTP binding makes it ([`call_kind`]).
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
/// served behind the audit recorder — the table this service's definition routes from.
///
/// EVERY one is here — the 70 operations `smithy_query(query="list_operations")` lists — so
/// an operation is auditable because this service serves it and not because someone
/// remembered to add it; one this emulator has not implemented answers 501 and the wrapper
/// records nothing for it, so such an operation becomes auditable the moment it serves a
/// call. The table is what the service's definition routes from, so a key missing from it
/// would be a request this service could no longer serve at all.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(EksAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        activate_certificate_authority::ActivateCertificateAuthority,
        associate_access_policy::AssociateAccessPolicy,
        associate_encryption_config::AssociateEncryptionConfig,
        associate_identity_provider_config::AssociateIdentityProviderConfig,
        cancel_update::CancelUpdate,
        create_access_entry::CreateAccessEntry,
        create_addon::CreateAddon,
        create_capability::CreateCapability,
        create_certificate_authority::CreateCertificateAuthority,
        create_cluster::CreateCluster,
        create_eks_anywhere_subscription::CreateEksAnywhereSubscription,
        create_fargate_profile::CreateFargateProfile,
        create_nodegroup::CreateNodegroup,
        create_pod_identity_association::CreatePodIdentityAssociation,
        delete_access_entry::DeleteAccessEntry,
        delete_addon::DeleteAddon,
        delete_capability::DeleteCapability,
        delete_certificate_authority::DeleteCertificateAuthority,
        delete_cluster::DeleteCluster,
        delete_eks_anywhere_subscription::DeleteEksAnywhereSubscription,
        delete_fargate_profile::DeleteFargateProfile,
        delete_nodegroup::DeleteNodegroup,
        delete_pod_identity_association::DeletePodIdentityAssociation,
        deregister_cluster::DeregisterCluster,
        describe_access_entry::DescribeAccessEntry,
        describe_addon::DescribeAddon,
        describe_addon_configuration::DescribeAddonConfiguration,
        describe_addon_versions::DescribeAddonVersions,
        describe_capability::DescribeCapability,
        describe_certificate_authority::DescribeCertificateAuthority,
        describe_cluster::DescribeCluster,
        describe_cluster_versions::DescribeClusterVersions,
        describe_eks_anywhere_subscription::DescribeEksAnywhereSubscription,
        describe_fargate_profile::DescribeFargateProfile,
        describe_identity_provider_config::DescribeIdentityProviderConfig,
        describe_insight::DescribeInsight,
        describe_insights_refresh::DescribeInsightsRefresh,
        describe_nodegroup::DescribeNodegroup,
        describe_pod_identity_association::DescribePodIdentityAssociation,
        describe_update::DescribeUpdate,
        disassociate_access_policy::DisassociateAccessPolicy,
        disassociate_identity_provider_config::DisassociateIdentityProviderConfig,
        list_access_entries::ListAccessEntries,
        list_access_policies::ListAccessPolicies,
        list_addons::ListAddons,
        list_associated_access_policies::ListAssociatedAccessPolicies,
        list_capabilities::ListCapabilities,
        list_certificate_authorities::ListCertificateAuthorities,
        list_clusters::ListClusters,
        list_eks_anywhere_subscriptions::ListEksAnywhereSubscriptions,
        list_fargate_profiles::ListFargateProfiles,
        list_identity_provider_configs::ListIdentityProviderConfigs,
        list_insights::ListInsights,
        list_nodegroups::ListNodegroups,
        list_pod_identity_associations::ListPodIdentityAssociations,
        list_tags_for_resource::ListTagsForResource,
        list_updates::ListUpdates,
        register_cluster::RegisterCluster,
        start_insights_refresh::StartInsightsRefresh,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_access_entry::UpdateAccessEntry,
        update_addon::UpdateAddon,
        update_capability::UpdateCapability,
        update_cluster_config::UpdateClusterConfig,
        update_cluster_version::UpdateClusterVersion,
        update_eks_anywhere_subscription::UpdateEksAnywhereSubscription,
        update_nodegroup_config::UpdateNodegroupConfig,
        update_nodegroup_version::UpdateNodegroupVersion,
        update_pod_identity_association::UpdatePodIdentityAssociation,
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
        "/smithy-model/com-amazonaws-eks-awswesleyfrontend.json"
    );

    /// The trait the model marks a shape whose values are secret with.
    const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

    /// The trait that carries an operation's HTTP binding, whose `method` is this API's own
    /// statement of whether a call reads or changes.
    const HTTP_TRAIT: &str = "smithy.api#http";

    /// The request method the model binds a READ of this API to.
    const READ_METHOD: &str = "GET";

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
    /// reported state exactly when this API binds its operation to the read method, or when
    /// it is one of the two reads this API binds to `POST`
    /// ([`REPORTING_WITHOUT_A_READ_METHOD`]).
    ///
    /// The names and the methods come from the model rather than from a second hand-written
    /// list, so an operation whose binding says one thing and this recorder another fails
    /// here — which is the one way the two could drift, since neither the request nor the
    /// response says whether a call changed anything.
    #[test]
    fn the_recorded_read_only_flag_follows_the_apis_own_request_method() {
        for (operation, shape) in operations(&model()) {
            let method = shape["traits"][HTTP_TRAIT]["method"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let expected = method == READ_METHOD
                || REPORTING_WITHOUT_A_READ_METHOD.contains(&operation.as_str());
            assert_eq!(
                records_read_only(&operation),
                expected,
                "case {operation}: bound to {method}, so expected readOnly {expected}, got {}",
                records_read_only(&operation)
            );
        }
    }

    /// RULE: every operation named as a read without the read method is one this model
    /// actually binds, and binds to something other than that method — so a name left behind
    /// by a model change cannot sit in that list unnoticed.
    #[test]
    fn each_read_without_the_read_method_is_an_operation_this_model_binds_otherwise() {
        let bound = operations(&model());
        for named in REPORTING_WITHOUT_A_READ_METHOD {
            let shape = bound
                .iter()
                .find(|(operation, _)| operation == named)
                .map(|(_, shape)| shape.clone())
                .unwrap_or_else(|| panic!("case {named}: the model binds no such operation"));
            let method = shape["traits"][HTTP_TRAIT]["method"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert_ne!(
                method, READ_METHOD,
                "case {named}: bound to {method}, so it needs no entry of its own"
            );
        }
    }

    /// RULE held to the model: a record withholds exactly the members the model marks
    /// `@sensitive`. This model marks none, so its records withhold nothing — and a member
    /// the model later marks secret fails here instead of being recorded in event history.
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
