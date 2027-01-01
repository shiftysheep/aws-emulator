// SPDX-License-Identifier: CC0-1.0

//! The constraints of this model the framework's boundary DECLARES and cannot APPLY, applied
//! before any handler of this service runs: the `@pattern`s no boundary walk can evaluate, the
//! value sets this service publishes WIDER than its model declares, and the name labels this
//! service deliberately keeps off that walk.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value the expression does not
//! admit is refused `ValidationException` (HTTP 400) naming that member, before any state
//! this service holds is looked at — so a malformed value never reaches the store, is never
//! persisted and is never answered as a lookup failure instead. That holds for EVERY
//! expression the model declares, including one no character grammar can state on its own.
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and treats
//! one it cannot compile as satisfied, and that crate has no look-around, so a member whose
//! expression carries one was admitted whatever it held
//! (`::service_common::unapplied_patterns`, the tree's statement of this rule and its home,
//! which this module calls).
//!
//! Neither a member nor an expression is named here: which positions of an operation's input
//! carry such an expression is read off that operation's own input schema, and the CHECK is
//! the model's own expression text. So the requirement reaches a request for whatever member
//! of whatever operation declares one, and a model refresh needs no edit here.
//!
//! What is this service's OWN, and all that lives here: the error code such a refusal
//! travels under, and the words — the one envelope every constraint refusal of this service
//! is carried in ([`super::validation`]), so a clause about one member reads the same
//! whichever walk found it. The clauses about ONE member keep the order the framework's own
//! leaf walk collected them in — a bound before an expression — which is the order this
//! service already states two clauses about one value in
//! ([`super::instance_authorization::resource_name_refusal`]).
//!
//! # The other constraint a walk does not apply: a label taken off it
//!
//! A resource NAME label of this service is judged only once the addressed instance is
//! authorized, so its modelled constraint is taken off the boundary walk and restated beside
//! that authorization ([`super::instance_authorization`]). That moves WHEN the label is
//! judged; it must not change WHICH clauses a refusal carries. A request breaking such a label
//! AND a member the walk still judges is refused by the walk, before the handler that would
//! have stated the label's clause runs — so this layer, which has both the request and the
//! operation, restores that clause into the same envelope, counted and ordered with the walk's
//! own. A request whose only invalid values are those labels is handed on untouched, which is
//! what keeps the authorization ahead of them.
//!
//! # The value set a walk reads off the model
//!
//! A member whose PUBLISHED value set is wider than the modelled one is kept off that walk for
//! the opposite reason: the set that walk would apply is the model's, which refuses a value the
//! service accepts and advertises ([`super::validation::published_value_sets`]). That is a
//! constraint of the REQUEST like any other — nothing about it belongs after an address
//! resolves — so it is judged here, before any handler, and stated in the same envelope as the
//! walk's own clauses.
//!
//! # Why a wrapper
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so the expression cannot be applied there: it has to be applied
//! to the REQUEST, against the input schema of the operation the request named. A
//! per-operation wrapper has both, which is why this is one.
//!
//! Every operation of this service is served behind it, because which of them declare such an
//! expression is read off their input schemas rather than listed anywhere. An operation whose
//! input declares none and holds no label back pays almost nothing — the schema is read first,
//! and a request it has nothing to say about is handed straight on — and a request the wrapper
//! does not refuse is served by exactly the operation the generated table names, so every
//! status, shape and message this service answers with is unchanged. The cost of the pass is
//! the deliberate one every per-operation refusal layer pays: a request whose operation
//! declares such an expression, or holds a label back, is read twice, here and in the
//! operation's own sequence, because the framework hands no already-built input to an
//! operation.

use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::front_door::worded_rejection;
use ::service_common::unapplied_patterns::{
    stated_together_keeping_clause_order, unapplied_violations,
};
use ::service_common::validation::{refusing_violations, submitted_request_leaves};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refused,
    ServerHttpProtocol, Service,
};

/// How one operation's request is read for a violation set: the shared collecting walks of
/// `::service_common`, each already instantiated for that operation's input shape.
type CollectingViolations = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// How one operation's request is read for its submitted leaves, paired with the member path
/// the validating walk reports each at.
type ReadingLeaves = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(String, String)>;

/// One modelled operation of this service, served so that every constraint its request
/// breaks is stated — the ones the boundary validator applies, the ones it declares and
/// cannot, and the name labels kept off its walk
/// ([`super::instance_authorization::name_labels_kept_off_the_walk`]).
///
/// It makes no routing decision and holds no state of its own: `served` is the operation the
/// generated routing table names for this key, built from the SAME shared engine, and a
/// request this wrapper has nothing to say about is handed to it untouched.
///
/// What the check needs of the operation it stands in front of is its modelled name, its
/// input schema and the three reads of its request — nothing that varies at the TYPE level
/// once those are in hand — so they are held as values rather than as a type parameter: the
/// decision below is then ONE compiled body serving every operation of this service, instead
/// of one per operation in a binary that links every service of this workspace.
struct ApplyingEveryModelledPattern {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// That operation's modelled name, which decides whether it holds a name label back.
    name: &'static str,
    /// Its input schema: where the declared expressions and the clause order are read off.
    input_schema: &'static Schema,
    /// The constraints the boundary validator DECLARES and cannot apply, for this operation.
    unapplied: CollectingViolations,
    /// The constraints that validator DOES apply, from the same shared collecting walk its
    /// own refusal travels through.
    walked: CollectingViolations,
    /// The request's submitted leaves, which a held-back name label is judged against.
    leaves: ReadingLeaves,
}

impl ApplyingEveryModelledPattern {
    /// Serve `served` — the operation `Op` — behind this check.
    fn new<Op: Operation>(served: Box<dyn ErasedOperation>) -> Self {
        Self {
            served,
            name: Op::NAME,
            input_schema: Op::INPUT_SCHEMA,
            unapplied: unapplied_violations::<Op>,
            walked: refusing_violations::<Op>,
            leaves: submitted_request_leaves::<Op>,
        }
    }
}

impl ApplyingEveryModelledPattern {
    /// How this service refuses `req` when it breaks a constraint the boundary validator
    /// will not apply — an expression it cannot compile, or a name label this service judges
    /// after the addressed instance is authorized and so keeps off that walk
    /// ([`super::instance_authorization::name_labels_kept_off_the_walk`]) — or `None` when it
    /// breaks none, which leaves the request to the operation behind this one, whose refusals
    /// are unchanged.
    ///
    /// A held-back label is restored ONLY into a refusal that is happening anyway: a request
    /// whose only invalid values are those labels is handed on, so the instance is authorized
    /// before they are judged, and one that also breaks a member the walk judges carries both
    /// the walk's clauses and theirs — the parity the module that holds those labels states.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it: a layer that read the request with a different codec from the
        // operation behind it would find a different violation set, or none at all.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        // Read first, and for most requests the whole of this layer's work: an operation
        // whose input declares no such expression, holds no label back and holds no member to
        // a published value set, and a request whose values satisfy the ones it does, is handed
        // straight on.
        let unapplied = (self.unapplied)(protocol, req);
        let held_back = super::instance_authorization::name_labels_kept_off_the_walk(self.name);
        let published =
            super::validation::published_value_sets::members_held_to_a_published_set(self.name);
        if unapplied.is_empty() && held_back.is_empty() && published.is_empty() {
            return None;
        }
        // The request's own values, read once for both classes judged outside the walk.
        let leaves = if held_back.is_empty() && published.is_empty() {
            Vec::new()
        } else {
            (self.leaves)(protocol, req)
        };
        let mut outside_the_walk = unapplied;
        // A member held to a PUBLISHED value set is a constraint of the REQUEST like any
        // other, so it is judged here whether or not anything else refuses the request: it was
        // taken off the walk because the set that walk reads is the model's, not because the
        // judgement belongs after the address resolves.
        if !published.is_empty() {
            outside_the_walk.extend(super::validation::published_value_sets::violations(
                published, &leaves,
            ));
        }
        // The constraints the boundary DOES apply, from the same shared collecting walk the
        // framework's own refusal travels through, so a request breaking both classes is one
        // counted refusal stating a clause for each.
        let walked = (self.walked)(protocol, req);
        if walked.is_empty() && outside_the_walk.is_empty() {
            // Nothing refuses this request before a handler: whatever its held-back labels
            // hold is the handler's to judge, after the instance is authorized.
            return None;
        }
        if !held_back.is_empty() {
            outside_the_walk.extend(super::instance_authorization::name_label_violations(
                held_back, &leaves,
            ));
        }
        if outside_the_walk.is_empty() {
            // Only clauses the walk itself found: its own refusal states them, unchanged.
            return None;
        }
        let violations =
            stated_together_keeping_clause_order(self.input_schema, walked, outside_the_walk);
        // `envelope` answers `None` only for an empty violation set, which the guards above
        // have already left to the operation or to the walk.
        let message = super::validation::envelope(&violations)?;
        Some(worded_rejection(
            svc,
            req,
            violations,
            Refused {
                code: super::validation::VALIDATION_EXCEPTION.to_string(),
                message,
            },
        ))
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

/// The same modelled operations the generated table holds, each served behind the check,
/// and each built from the SAME shared engine so a wrapped operation reads and writes the
/// one store.
///
/// EVERY operation of this model is listed, because which of them declare an expression the
/// boundary cannot apply is read off their own input schemas rather than from this list.
pub(super) fn applying_every_modelled_pattern<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_each!(
        &mut table,
        engine,
        create_bill_of_materials_import_job::CreateBillOfMaterialsImportJob,
        create_data_integration_flow::CreateDataIntegrationFlow,
        create_data_lake_dataset::CreateDataLakeDataset,
        create_data_lake_namespace::CreateDataLakeNamespace,
        create_instance::CreateInstance,
        delete_data_integration_flow::DeleteDataIntegrationFlow,
        delete_data_lake_dataset::DeleteDataLakeDataset,
        delete_data_lake_namespace::DeleteDataLakeNamespace,
        delete_instance::DeleteInstance,
        get_bill_of_materials_import_job::GetBillOfMaterialsImportJob,
        get_data_integration_event::GetDataIntegrationEvent,
        get_data_integration_flow::GetDataIntegrationFlow,
        get_data_integration_flow_execution::GetDataIntegrationFlowExecution,
        get_data_lake_dataset::GetDataLakeDataset,
        get_data_lake_namespace::GetDataLakeNamespace,
        get_instance::GetInstance,
        list_data_integration_events::ListDataIntegrationEvents,
        list_data_integration_flow_executions::ListDataIntegrationFlowExecutions,
        list_data_integration_flows::ListDataIntegrationFlows,
        list_data_lake_datasets::ListDataLakeDatasets,
        list_data_lake_namespaces::ListDataLakeNamespaces,
        list_instances::ListInstances,
        list_tags_for_resource::ListTagsForResource,
        send_data_integration_event::SendDataIntegrationEvent,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_data_integration_flow::UpdateDataIntegrationFlow,
        update_data_lake_dataset::UpdateDataLakeDataset,
        update_data_lake_namespace::UpdateDataLakeNamespace,
        update_instance::UpdateInstance,
    );
    table
}
