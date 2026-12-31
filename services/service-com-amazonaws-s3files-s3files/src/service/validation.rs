// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request its own modelled constraints refuse before any handler
//! runs.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused with
//! `400 ValidationException` over one clause per violation, each naming the value that was
//! rejected, the member path it sat at and the requirement it failed, under the count the
//! envelope opens with. Four of those halves are AWS's rather than the framework's walk's:
//!
//! * a `@pattern` requirement quotes the expression WITHOUT the whole-value anchors a model
//!   adds to express the match AWS's own pattern makes implicitly
//!   (`service_common::validation::unanchored`);
//! * a value outside an enumerated type's set is refused with the requirement on the member
//!   — that it hold a valid value of its type — and nothing of the set the type admits
//!   (`service_common::validation_message::enum_validity_clause`);
//! * a `@length` on a list or a map is checked ON THE MEMBER, before the walk descends into
//!   the elements, so the only rendering the framework has for the rejected value is a
//!   SUMMARY of its size — `<n> items` for a list, `<n> entries` for a map
//!   (`vendor/smithy-schema-server/src/constraints.rs`) — which is not a value any caller
//!   sent. AWS states the collection itself there: a list as `[<element>, …]`;
//! * a constraint the ELEMENTS of a collection broke is reported by the framework once per
//!   offending element, at `<collection>.<position>.member`, naming only the constraint that
//!   element broke; AWS states ONE clause at `<collection>`, quoting the whole list and
//!   listing every requirement the element shape declares. So one list breaking an element
//!   constraint is ONE validation error about one member, however many of its elements broke
//!   it and however many constraints each broke.
//!
//! # Why a wrapper
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, so neither collection
//! above can be recovered there. [`StatingSubmittedValues`] is where they are: a
//! per-operation wrapper, which has the request and can re-read it. The two halves that need
//! nothing but the violations — the `@pattern` rendering and the enumerated-type requirement
//! — are stated by [`stated_refusal`] from BOTH layers, so an operation served without the
//! collection pass ([`super::stated_error_bodies`]) words its refusals identically.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and the
//! submitted collections come from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_mapped_echoes`, which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns every
//! bound on what one clause may quote), the restoring rule, the grouping, the element sets,
//! every requirement sentence and the envelope are `service_common::validation_message`'s,
//! each ungrouped clause is the framework's own `Violation::message`, and the status and the
//! wire envelope come from the framework's refusal channel.
//!
//! # Why the turnkey wrapper cannot serve this service
//!
//! The RULE and every rendering are therefore shared; what is local is the few lines of
//! wrapper that reach them, as they are in the sibling services that have their own clause
//! renderings to apply (`service-com-amazonaws-cloudhsmv2-baldrapiservice`,
//! `service-com-amazonaws-rolesanywhere-rolesanywhere` and
//! `service-com-amazonaws-route53domains-route53domains-v20140515` each carry one). The
//! tree's turnkey wrapper (`service_common::submitted_collections::StatedClauseTable` over
//! `QuotingSubmittedCollections`) states every clause it does not GROUP with the framework's
//! own wording, and it has no knob for either restatement this service owns — the `@pattern`
//! quoted without its whole-value anchors and the requirement an enumerated type's value
//! earns — so a refusal that carries one of those beside a collection clause would be answered
//! half in AWS's words and half in the framework's. Its sibling
//! `service_common::submitted_collections::AnsweringAs` carries no clause of its own and IS
//! used here, for the operations that need no collection pass
//! ([`super::stated_error_bodies`]).

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use service_common::validation::{refusing_violations_with_mapped_echoes, SubmittedEcho};
use service_common::validation_message::{
    aws_validation_refusal_over_elements_quoting_withholding_violations_stating_clauses as stated_clauses_over_elements,
    enum_validity_clause, quoting_the_submitted_collection,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service, Violation,
};

/// The `@pattern` rendering this service's refusals use: the expression WITHOUT the
/// whole-value anchors a model adds to express the match AWS's own pattern makes implicitly
/// (`service_common::validation::unanchored`, the one home for that rendering). The CHECK
/// always ran the model's pattern as written; this is the quoting alone.
fn as_this_service_quotes_it(pattern: &str) -> String {
    ::service_common::validation::unanchored(pattern)
}

/// The refusal this service states for `refusal`, with the collection a clause about a
/// collection member quotes answered by `quoted_collection` and the element sets read off
/// `input_schemas` — or `None` when there is nothing to state.
///
/// The ONE statement of this service's constraint refusals: both layers reach it, so the
/// wording cannot differ between an operation served with the collection pass and one served
/// without it. `quoted_collection` answers, for a member path a clause is stated at, the
/// collection that member held — the one value no violation carries — and `None` from it
/// states the clause without that value, which is the fail-safe direction.
fn stated_refusal_over(
    refusal: &Refusal,
    input_schemas: &[&'static Schema],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    stated_clauses_over_elements(
        refusal,
        input_schemas,
        as_this_service_quotes_it,
        quoted_collection,
        // Nothing is withheld: this model marks no input member `@sensitive`, so every
        // clause quotes the value the request carried, which is the one place a refusal
        // reports a caller's own input back.
        |_: &Violation| false,
        enum_validity_clause,
    )
}

/// [`stated_refusal_over`] for the layer that holds the violations ALONE — the service's own
/// refusal seam, which is never handed the request they were found in.
///
/// The two halves a request is needed for (the collection a clause quotes, the clause an
/// element constraint is grouped into) are therefore not stated here; every other half —
/// the `@pattern` rendering, the enumerated-type requirement, the member paths, the
/// envelope, the count and the error code — is the same body the per-operation layer runs.
pub(super) fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    stated_refusal_over(refusal, &[], &|_| None)
}

/// One modelled operation, served so that a constraint refusal states the collection the
/// request carried and groups a collection's element constraints at the collection member.
///
/// The local half of the shared layer this module's header names: it reaches the shared walk,
/// the shared statement and the framework's own refusal channel, and holds nothing of its own.
///
/// It makes no routing decision and holds no state: the operation it wraps is the one the
/// generated routing table names for the same key, built from the SAME shared engine, and a
/// request this wrapper does not refuse is handed to it untouched — so the framework still owns
/// the whole deserialize -> validate -> handle -> serialize sequence and every status, shape
/// and message it answers with.
///
/// The cost is DELIBERATE: the request's body is read twice, here and in the operation's own
/// sequence, because the framework hands no already-built input to an operation. Which
/// operations pay it is this service's own choice ([`super::stated_error_bodies`]).
pub(super) struct StatingSubmittedValues<Op> {
    operation: Op,
}

impl<Op> StatingSubmittedValues<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    pub(super) fn new(operation: Op) -> Self {
        Self { operation }
    }
}

impl<Op> ErasedOperation for StatingSubmittedValues<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The whole refusal is decided — and the borrow of the definition it is rendered
        // through taken and dropped — BEFORE any await: `&dyn ErasedServiceDefinition` is
        // not `Sync`, so holding one across one would make this future non-`Send`. Deciding
        // it before the future is built also keeps this layer one compiled state machine for
        // every operation it wraps (`service_common::served_future`).
        if let Some(refused) = stating_refusal::<Op>(svc, req) {
            return ::service_common::served_future::answered(
                super::modelled_error_code::with_modelled_error_code(refused),
            );
        }
        ::service_common::served_future::answered_through(
            self.operation.run(svc, req, ctx),
            super::modelled_error_code::with_modelled_error_code,
        )
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The refusal `req` earns from `Op`'s own modelled constraints — or `None` for a request
/// those constraints do not refuse at all, which is every request the operation goes on to
/// serve.
fn stating_refusal<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    // The collecting walk reads the request with the codec of the protocol THIS REQUEST is
    // served in, resolved the way the framework's own dispatch resolves it, so the input read
    // here is the input the operation's own sequence reads.
    let wire = svc.definition().wire_protocol(req);
    let (refusing, submitted_lists): (Vec<(Violation, SubmittedEcho)>, HashMap<String, String>) =
        refusing_violations_with_mapped_echoes::<Op>(wire.protocol(), req);
    if refusing.is_empty() {
        return None;
    }
    // Only the walk above is about `Op` at all: the deciding below takes this operation's
    // input SCHEMA as a value, so it is ONE compiled body for every operation this layer wraps
    // rather than one per operation.
    stating_refusal_of(Op::INPUT_SCHEMA, refusing, submitted_lists, svc, req)
}

/// [`stating_refusal`] once the request has been READ: the violations the walk found and the
/// collections it recorded, stated against the operation's input schema as a VALUE — the one
/// body of that statement, with nothing in it about the operation's own type.
fn stating_refusal_of(
    input_schema: &'static Schema,
    refusing: Vec<(Violation, SubmittedEcho)>,
    submitted_lists: HashMap<String, String>,
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    // A clause about a collection's own `@length` quotes the collection from the ECHO the
    // collecting walk recorded for that member, in place of the summary of its size the
    // framework's walk stored; one stated AT a collection for a constraint its elements broke
    // quotes the whole list, which the same walk recorded under the member path the clause is
    // stated at.
    let violations: Vec<Violation> = refusing
        .into_iter()
        .map(|(violation, echo)| quoting_the_submitted_collection(violation, echo))
        .collect();
    let reported = violations.clone();
    let refused = stated_refusal_over(
        &Refusal::Invalid(violations),
        &[input_schema],
        &|member| submitted_lists.get(member).cloned(),
    )?;
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(reported),
        Some(refused),
        req,
    ))
}
