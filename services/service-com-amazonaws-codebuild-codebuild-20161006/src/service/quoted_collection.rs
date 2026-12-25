// SPDX-License-Identifier: CC0-1.0

//! The one half of a constraint refusal of this service that [`super::refusal`] cannot
//! state: the COLLECTION a clause about a collection member is about.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, over
//! one clause per violation, each naming the value that was rejected, the member path it sat
//! at and the requirement it failed. The value is the only place the request's own input is
//! reported back, so a client comparing it against what it sent has to see its own input.
//!
//! A `@length` on a list is checked ON THE MEMBER, before the validating walk descends into
//! the elements, so the only rendering the framework has for the rejected value there is a
//! SUMMARY of its size — `<n> items`
//! (`vendor/smithy-schema-server/src/constraints.rs`) — which is not a value any caller
//! sent. The value the clause states is the list itself: its elements in request order,
//! comma-separated, in brackets.
//!
//! # Why a per-operation layer, and why this service's own
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, so the elements cannot be
//! recovered there. This layer is where they can: a per-operation wrapper, which has the
//! request and can re-read it.
//!
//! The tree's TURNKEY wrapper for that
//! (`service_common::submitted_collections::StatedClauseTable` over
//! `QuotingSubmittedCollections`) states each clause with the FRAMEWORK's own sentence and
//! assembles the message itself, taking only the error code and the answered-as hook from the
//! service. This service does not word its refusals that way: a violation of a rule CodeBuild
//! states ITSELF is the whole answer ([`super::refusal`] — the empty-identifier-list
//! sentences, the over-long input resource list, the timeout windows, the name character sets,
//! the sort criterion), and the shared pass would drop every one of them from any refusal that
//! also carries a quoted collection. So this service words the whole refusal through its own
//! seam and reaches the SHARED rule and the SHARED renderings from here, the way the sibling
//! services with their own clause wording do
//! (`service-com-amazonaws-rolesanywhere-rolesanywhere/src/service/submitted_collections.rs`,
//! `service-com-amazonaws-cloudhsmv2-baldrapiservice`,
//! `service-com-amazonaws-cognitoidentity-awscognitoidentityservice`): what is local is the
//! few lines of wrapper that reach them.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and the
//! rendered collections come from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_echoes`, which runs the protocol's
//! own deserializer and the framework's own `constraints::validate` and owns every bound on
//! what one clause may quote), the restoring rule is
//! `service_common::validation_message::quoting_the_submitted_collection`, the whole message
//! is the one [`super::refusal`] words every other refusal of this service with, and the
//! status and the wire envelope come from the framework's own refusal channel. A refusal with
//! no such clause is left to that channel untouched, so a request this layer changes nothing
//! about is answered exactly as before — through [`super::served_operation`], which is the
//! layer every other request of this service is served through.
//!
//! # Which clauses quote their collection, and which keep the framework's summary
//!
//! Every clause stated at a member the shared walk could render the submitted collection of —
//! a list of SCALARS, including the EMPTY list a request carried nothing in, which renders as
//! `[]`. Two classes keep the framework's own count summary, both the fail-safe direction: a
//! list whose elements have no text rendering of their own, and a member whose value the walk
//! WITHHELD — one the model marks `@sensitive`, where a clause quoting the collection would be
//! the one place that value could still be disclosed. Past the walk's own position and byte
//! bounds the summary stands too. The clause still names the member, the requirement and the
//! bound that was broken.
//!
//! A clause about a constraint one ELEMENT of a list broke quotes that list as well. Such a
//! clause is stated at the LIST member ([`super::refusal`]), so the value it quotes is the
//! whole list the request carried — which no violation carries at all, since the walk checked
//! the element shape's constraint on one element and recorded that element's own value.
//!
//! The operations served through this pass are the ones whose input declares a list whose
//! elements the walk can render and whose clause can quote one — a list the model BOUNDS, or
//! one whose element shape carries constraints of its own ([`quoting_submitted_collections`]):
//! an operation whose model declares neither can never produce such a clause, and a request to
//! it is not read twice for nothing.

use ::std::collections::HashMap;
use ::std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::validation::{
    list_of_element, modelled_instant, refusing_violations_with_mapped_echoes_printing,
    submitted_request_leaves, PrintedStructures, SubmittedEcho,
};
use ::service_common::validation_message::quoting_the_submitted_collection;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refused,
    Service, Violation,
};

/// One modelled operation, served so that a constraint clause about a collection member
/// states the collection the request carried.
///
/// Zero-sized: it holds no engine and no operation instance. It carries the operation TYPE,
/// which is all it needs — the input shape to read the request into and that shape's
/// `Schema` to read it against — and hands a request it does not refuse to the layer the
/// generated routing table is reached through ([`super::served_operation`]), so there is no
/// second instance of any operation and no second store.
///
/// The cost is DELIBERATE: the body of a request to one of these operations is read twice,
/// here and in the operation's own sequence, because the framework hands no already-built
/// input to an operation.
struct QuotingSubmittedCollection<Op> {
    /// The operation this wrapper reads the request for; carried as a type, not a value.
    operation: PhantomData<fn() -> Op>,
}

impl<Op> QuotingSubmittedCollection<Op> {
    /// The wrapper for one operation type. Const because it holds nothing.
    const fn new() -> Self {
        Self {
            operation: PhantomData,
        }
    }
}

impl<Op: Operation> ErasedOperation for QuotingSubmittedCollection<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that await
            // would make this future non-`Send`.
            if let Some(refused) = quoting_refusal::<Op>(svc, req) {
                return refused;
            }
            super::served_operation::SERVED_OPERATION_LAYER
                .run(svc, req, ctx)
                .await
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names, which is where the model bakes them, so wrapping an operation
    /// cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// The refusal `req` earns from `Op`'s own constraints when at least one of its clauses can
/// state a collection the request submitted — or `None`, which is every other request,
/// including one these constraints refuse only by clauses this changes nothing about, so the
/// framework's own channel answers it exactly as before.
///
/// Only the READ of the request is per-operation — the operation's own deserializer and the
/// `Schema` its violations were found against. Everything the read yields is then stated by
/// one body shared by every operation of the pass ([`quoting_refusal_of`]), so wiring another
/// operation into the table adds no second copy of it: this is one function compiled once per
/// served operation, and the service crate is linked into a binary that carries every service
/// of the workspace.
fn quoting_refusal<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let (refusing, lists) = refusing_violations_with_mapped_echoes_printing::<Op>(
        svc.definition().protocol(),
        req,
        // The layer in front of CodeBuild prints a modelled structure over every member its
        // shape DECLARES, in declaration order, with one the request left unset as `null` —
        // which is what its recorded refusals carry where a clause quotes a collection of
        // structures, rather than the client-SDK form that prints only the members that were
        // set. One choice for the service: two operations quoting a structure must not print
        // it two ways.
        PrintedStructures::MembersDeclared,
        // An instant keeps the MODELLED wire form the framework's own walk states; nothing
        // about the printed form is recorded for this service.
        modelled_instant,
    );
    // What the CONFIGURATION this request asks for earns, asked only of a request the walk
    // refused — the one rule this service answers before the model's own bounds
    // ([`super::source_versions`]) — and read from the same deserializer the violations came
    // from, so it is read off the very input they were found in.
    let stated_configuration = (!refusing.is_empty())
        .then(|| submitted_request_leaves::<Op>(svc.definition().protocol(), req))
        .as_deref()
        .and_then(|leaves| super::source_versions::sentence(Op::INPUT_SCHEMA, leaves));
    quoting_refusal_of(
        svc,
        req,
        Op::INPUT_SCHEMA,
        refusing,
        lists,
        stated_configuration,
    )
}

/// [`quoting_refusal`] once the request has been READ: the violations as the walk found them,
/// each paired with how a clause may state the value it is about, and the collections a clause
/// may quote keyed by the member path they are stated at — against `input`, the schema of the
/// operation's input they were found for.
///
/// Takes the read's results rather than the operation TYPE, so the whole statement of such a
/// refusal is compiled once for the service instead of once per operation.
fn quoting_refusal_of(
    svc: &dyn Service,
    req: &RtRequest,
    input: &'static Schema,
    refusing: Vec<(Violation, SubmittedEcho)>,
    lists: HashMap<String, String>,
    stated_configuration: Option<&'static str>,
) -> Option<RtResponse> {
    let mut quoted_a_collection = false;
    // Each violation as the walk found it, paired with the collection a clause stated at its
    // member quotes: the sentence this service states is chosen from the former and the
    // shared envelope's clause from the latter ([`super::refusal::message_quoting`]).
    let mut stated: Vec<(Violation, Option<String>)> = Vec::with_capacity(refusing.len());
    for (violation, echo) in refusing {
        // A value the validating walk WITHHELD is not put back: the walk drops the value of a
        // member the model marks `@sensitive` as it records the violation, and a clause
        // quoting the collection would be the one place it could still be disclosed. The
        // clause still names the member, the requirement and the bound that was broken.
        let collection = if violation.sensitive {
            None
        } else if let Some(list) = list_of_element(&violation.path) {
            // A constraint one of a list's ELEMENTS broke is stated at the LIST member, whose
            // clause quotes the whole list — which no violation carries, because the walk
            // checked that constraint on one element and reported the element's own value.
            lists.get(list).cloned()
        } else {
            let quoted = quoting_the_submitted_collection(violation.clone(), echo);
            (quoted.value != violation.value)
                .then_some(quoted.value)
                .flatten()
        };
        quoted_a_collection |= collection.is_some();
        stated.push((violation, collection));
    }
    if !quoted_a_collection {
        return None;
    }
    // Every sentence, the envelope over the clauses and the error code are the ones this
    // service words every other refusal with — stated against THIS operation's input, which
    // is the input the violations were found against — so the only difference from the
    // refusal the framework's own channel would have rendered is the collection a clause
    // about a collection quotes.
    let message = super::refusal::message_quoting(&stated, Some(input), stated_configuration);
    let violations: Vec<Violation> = stated
        .into_iter()
        .map(|(violation, _)| violation)
        .collect();
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
        Some(Refused {
            code: super::refusal::REFUSAL_CODE.to_string(),
            message,
        }),
        req,
    ))
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table` as a
/// [`QuotingSubmittedCollection`] wrapper, keyed by the operation's own modelled name — the
/// routing key `ServerHttpProtocol::routing_key` resolves and the generated table is keyed
/// by, read off the operation rather than typed again here.
macro_rules! quoting_operations {
    ($table:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    QuotingSubmittedCollection::<crate::ops::$module::$operation<Eng>>::new(),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// The operations this service serves through the quoting pass: the ones whose input declares
/// a list whose elements have a text rendering and whose clause can quote the list — one the
/// model BOUNDS, or one whose element shape carries constraints of its own — which are the only
/// ones a clause quoting a collection can arise on.
///
/// Derived from the model rather than from the members one recording exercises:
/// `tests::every_quotable_collection_input_is_served_through_the_pass` rebuilds the set from
/// the Smithy model that ships beside this crate and fails when an input the model declares such
/// a collection on is missing from this table, or when one that declares none is in it.
///
/// Keyed by the routing key the protocol resolves — the operation's own modelled name — so a
/// wrapped operation cannot land under a key the protocol never resolves. Every other
/// operation is absent from this table and is served exactly as before.
pub(super) fn quoting_submitted_collections<Eng: Send + Sync + 'static>() -> OperationRoutingTable
{
    let mut table = OperationRoutingTable::new();
    quoting_operations!(
        table,
        batch_delete_builds::BatchDeleteBuilds,
        batch_get_build_batches::BatchGetBuildBatches,
        batch_get_builds::BatchGetBuilds,
        batch_get_command_executions::BatchGetCommandExecutions,
        batch_get_fleets::BatchGetFleets,
        batch_get_projects::BatchGetProjects,
        batch_get_report_groups::BatchGetReportGroups,
        batch_get_reports::BatchGetReports,
        batch_get_sandboxes::BatchGetSandboxes,
        create_fleet::CreateFleet,
        create_project::CreateProject,
        create_webhook::CreateWebhook,
        start_build::StartBuild,
        start_build_batch::StartBuildBatch,
        update_fleet::UpdateFleet,
        update_project::UpdateProject,
        update_webhook::UpdateWebhook,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    // The model reading, the shape-name spelling and the element-constraint question are the
    // crate's, shared with the sibling suites that ask the same of the same model
    // (`super::super::tests`).
    use super::super::tests::{constrains_its_elements, model_shapes, simple_name, MAX_MEMBER_DEPTH};

    /// The Smithy types a value has a TEXT rendering for, and so the element types a
    /// collection the shared walk can render is made of: the simple shapes, the enumerated
    /// ones, and the timestamp. A list of STRUCTURES (`TagList` of `Tag`) is not one of them —
    /// the walk records no leaf for an element that is itself a structure — so a clause about
    /// such a list keeps the framework's count summary and the operation that declares it is
    /// not read twice for nothing.
    const RENDERED_ELEMENT_TYPES: [&str; 13] = [
        "bigDecimal",
        "bigInteger",
        "blob",
        "boolean",
        "byte",
        "double",
        "enum",
        "float",
        "integer",
        "intEnum",
        "long",
        "short",
        "string",
    ];

    /// Whether `shape` is a LIST whose elements have a text rendering and whose clause can
    /// quote the list — the only kind of collection a clause of this service can be asked to
    /// quote.
    ///
    /// Two reasons a clause about such a list arises: the model BOUNDS the list, so its own
    /// `@length` can be broken, or its ELEMENT shape carries constraints of its own, so one
    /// element can break them and the clause is stated at the list
    /// (`super::super::refusal`). Either bound counts: a list the model bounds BELOW is one a
    /// request can break with too few elements.
    fn is_quotable_collection(
        shapes: &serde_json::Map<String, serde_json::Value>,
        shape: &serde_json::Value,
    ) -> bool {
        if shape["type"] != "list" {
            return false;
        }
        let renders = shape["member"]["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
            .and_then(|element| element["type"].as_str())
            .is_some_and(|element| RENDERED_ELEMENT_TYPES.contains(&element));
        if !renders {
            return false;
        }
        !shape["traits"]["smithy.api#length"].is_null() || constrains_its_elements(shapes, shape)
    }

    /// Whether the structure `shape` declares a quotable collection, at its own members or
    /// below them.
    fn declares_a_quotable_collection(
        shapes: &serde_json::Map<String, serde_json::Value>,
        shape: &serde_json::Value,
        depth: usize,
    ) -> bool {
        if depth == 0 {
            return false;
        }
        let Some(members) = shape["members"].as_object() else {
            return false;
        };
        members.values().any(|member| {
            member["target"]
                .as_str()
                .and_then(|target| shapes.get(target))
                .is_some_and(|target| {
                    is_quotable_collection(shapes, target)
                        || declares_a_quotable_collection(shapes, target, depth - 1)
                })
        })
    }

    /// RULE applied to the whole model: every operation whose input declares a collection a
    /// clause of this service can quote is served through the quoting pass, and no operation
    /// that declares none is — so an input the model gains such a collection on fails here
    /// instead of silently answering a clause with the framework's count summary, or with no
    /// value where the list the request carried belongs.
    ///
    /// The table is built over the unit engine: the wrappers hold no engine, so which engine
    /// type the table is instantiated for decides nothing about its membership.
    #[test]
    fn every_quotable_collection_input_is_served_through_the_pass() {
        let shapes = model_shapes();
        let table = quoting_submitted_collections::<()>();
        for (shape_id, shape) in &shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = simple_name(shape_id);
            let quotable = shape["input"]["target"]
                .as_str()
                .and_then(|target| shapes.get(target))
                .is_some_and(|input| {
                    declares_a_quotable_collection(&shapes, input, MAX_MEMBER_DEPTH)
                });
            assert_eq!(
                table.get(operation).is_some(),
                quotable,
                "case {operation:?}: an input that declares a quotable collection is served \
                 through the pass and one that does not is not; the model says \
                 quotable={quotable}"
            );
        }
    }
}
