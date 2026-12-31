// SPDX-License-Identifier: CC0-1.0

//! The value half of a constraint refusal, as the REQUEST carried it — the half the
//! framework's walk cannot state.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs,
//! over one clause per violation, each naming the value that was rejected, the member
//! path it sat at and the requirement it failed. The value is the only place the
//! request's own input is reported back, so a client comparing it against what it sent
//! has to see what it sent. Two things stand in the way, and both are properties of the
//! framework's rendering rather than of this service:
//!
//! * a value longer than the framework's own echo ceiling reaches a violation ELIDED —
//!   a byte-bounded prefix followed by `... [<n> bytes]`
//!   (`vendor/smithy-schema-server/src/constraints.rs`) — which is text no caller sent,
//!   where AWS quotes the submitted value WHOLE, however long it was; and
//! * a `@length` on a list is checked ON THE MEMBER, before the validating walk descends
//!   into its elements, so the only rendering the framework has for the rejected value
//!   there is a SUMMARY of its size (`<n> items`), where AWS states the elements the
//!   member held (`[<element>, …]`, each structure element as
//!   `<ShapeName>(<member>=<value>, …)`).
//!
//! The shared restoring rules
//! ([`::service_common::validation_message::quoting_the_whole_submitted_value`] and
//! [`::service_common::validation_message::quoting_the_submitted_collection`], the latter
//! reached through [`super::submitted_collections`], which states the model fact it needs)
//! are what this layer applies; the one case [`super::validation`] can already answer on
//! its own is the EMPTY collection, which the walk's `0 items` summary determines
//! completely.
//!
//! # Why a wrapper
//!
//! [`Service::override_refusal`] is handed the violations ALONE and never the request
//! they were found in, so neither the elided value nor the list's elements can be
//! recovered there. This is the layer that has the request: a per-operation wrapper,
//! which can re-read it. Every operation of this service is served through it
//! ([`super::management_events::audited_table`]), because every operation of this
//! service declares at least one length-bounded member and so can earn an elided clause
//! — the fidelity cannot be per-operation when the rule is not.
//!
//! # Why not the tree's shared wrapper
//!
//! `service_common::quoted_refusals` and `service_common::submitted_collections` carry
//! wrappers of the same shape, and a service whose refusal they can RENDER uses one of
//! those. Neither renders this service's: they word the refusal from the framework's
//! clause over each violation, where this service states a float member's value in its
//! modelled type, an enum value set in its own order, a `@pattern` requirement
//! unanchored, a `@sensitive` member's clause without its value and the clauses of ONE
//! member with the pattern first ([`super::validation`]) — and they restore ONE of the
//! two halves above, so a refusal breaking a collection's `@length` and quoting a long
//! value at once would lose a half. The wrapper here therefore makes no wording decision
//! at all: it hands the restated violations to that one seam.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and
//! the renderings come from the tree's shared collecting walk
//! ([`::service_common::validation::refusing_violations_with_declared_echoes_over`],
//! which runs the protocol's own deserializer and the framework's own
//! `constraints::validate` and owns every bound on what one clause may quote), the
//! restoring rules are the shared ones named above, the wording is
//! [`super::validation::refused`] (so the clauses, the envelope, the member paths, the
//! requirements and the withholding are stated in one place), and the status and the wire
//! envelope come from the framework's refusal channel.
//!
//! # The layer in front of it
//!
//! Because this wrapper is where every operation's request is held, it is also where the
//! DESERIALIZATION layer sits ([`super::unreadable_values`]): a value the modelled member it
//! is bound to cannot be READ from never became a value at all, so it is refused under the
//! protocol's own error BEFORE the constraint walk below runs — which is the order the two
//! layers run in, not a choice of this wrapper.
//!
//! A refusal no clause of which is restated is left to that channel untouched: the
//! request is handed to the wrapped operation, which owns deserialize -> validate ->
//! handle -> serialize and every modelled error, and the refusal it raises is worded
//! exactly as it was before. The cost is DELIBERATE and is the one every such wrapper in
//! the tree states: an accepted request's body is read twice, here and in the operation's
//! own sequence, because the framework hands no already-built input to an operation.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::validation_message::quoting_the_whole_submitted_value;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service, Violation,
};

use super::submitted_collections::{quoting_the_collection, MAX_ECHO_POSITIONS};

/// One modelled operation, served so that every constraint clause of its refusals quotes
/// the value the request carried: a long value WHOLE, and a collection member's `@length`
/// clause as the elements that member held.
pub(super) struct QuotingSubmittedValues<Op> {
    operation: Op,
    /// What this wrapper needs of the operation behind it, as plain data ([`Quoting`]).
    quoting: Quoting,
}

/// What serving one request through this wrapper needs of the operation behind it, with
/// no operation TYPE in it.
///
/// Carried as data so the body that uses it ([`run_quoting`]) is compiled ONCE for this
/// service rather than once per operation: every operation of this service is served
/// through this wrapper, and a body held inside the generic `run` below would put one copy
/// of the whole deserialize-screen-refuse sequence into the binary for each of them.
#[derive(Clone, Copy)]
struct Quoting {
    /// Restates the violations of one request against the input schema of the operation
    /// BEHIND this wrapper — `Op`'s own, or (for an operation already wrapped in another
    /// layer, which is no longer an [`Operation`]) the one named to
    /// [`QuotingSubmittedValues::over`].
    restate: Restate,
    /// The modelled operation behind this wrapper, by name: which member a request of it
    /// names its resource ARN in is read off it ([`super::arn_syntax`]).
    operation_name: &'static str,
    /// The input shape that operation's request is READ into, and the read itself — the
    /// two halves the DESERIALIZATION layer in front of the constraint walk needs
    /// ([`super::unreadable_values`]).
    input_schema: &'static ::aws_smithy_schema::Schema,
    read: super::unreadable_values::ReadInput,
    /// The members of that operation's request that cannot be sent TOGETHER, read off the
    /// request the walk refused ([`super::member_combinations`]).
    combination: CombinationRefusal,
}

/// The combination refusal one refused request earns, bound to one operation's input
/// schema ([`super::member_combinations::violation_refusal`]).
type CombinationRefusal = fn(
    &dyn ::smithy_server_runtime::ServerHttpProtocol,
    &RtRequest,
    &[Violation],
) -> Option<::smithy_server_runtime::Refused>;

/// How a wrapper restates the clauses that refuse one request: the collecting walk bound
/// to one operation's input schema, followed by the two restoring rules
/// ([`quoting_submitted_values`]).
type Restate =
    fn(&dyn ::smithy_server_runtime::ServerHttpProtocol, &RtRequest) -> Option<Refusing>;

/// What refuses ONE request: every violation its modelled constraints earned, with the
/// value half of each clause put back as the request carried it, and whether putting one
/// back changed a clause at all.
///
/// Both are carried because the two stages this layer runs read different halves: the ARN
/// screen is about the VALUES, whichever clause reports them, while the wording stage is
/// this layer's business only where a clause it restated would otherwise render the
/// framework's own text ([`QuotingSubmittedValues::run`]).
struct Refusing {
    violations: Vec<Violation>,
    restated: bool,
    /// The clauses this service's OWN readers found for a modelled constraint the walk
    /// cannot enforce ([`super::unenforced_patterns`]), stated after the walk's own.
    stated_here: Vec<Violation>,
    /// The lists the request carried, which a clause stated at a COLLECTION member quotes
    /// ([`super::validation::SubmittedLists`]) — collected only for a refusal whose
    /// clauses include one about a collection's ELEMENTS.
    lists: super::validation::SubmittedLists,
}

impl<Op: Operation> QuotingSubmittedValues<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    pub(super) fn new(operation: Op) -> Self {
        Self {
            operation,
            quoting: Quoting {
                restate: quoting_submitted_values::<Op>,
                operation_name: Op::NAME,
                input_schema: Op::INPUT_SCHEMA,
                read: super::unreadable_values::reading_the_input_of::<Op>,
                combination: super::member_combinations::violation_refusal::<Op>,
            },
        }
    }
}

impl<Op> QuotingSubmittedValues<Op> {
    /// Wrap an operation that is already wrapped in another layer — so it is an
    /// [`ErasedOperation`] but no longer an [`Operation`] — naming the operation `S` whose
    /// input schema its violations are collected against.
    ///
    /// This service's data plane is served that way: its row is filed behind the data-event
    /// delivery ([`super::data_events`]), and a clause of ITS refusals quotes the submitted
    /// value exactly as every other row's does.
    pub(super) fn over<S: Operation>(operation: Op) -> Self {
        Self {
            operation,
            quoting: Quoting {
                restate: quoting_submitted_values::<S>,
                operation_name: S::NAME,
                input_schema: S::INPUT_SCHEMA,
                read: super::unreadable_values::reading_the_input_of::<S>,
                combination: super::member_combinations::violation_refusal::<S>,
            },
        }
    }
}

impl<Op> ErasedOperation for QuotingSubmittedValues<Op>
where
    Op: ErasedOperation,
{
    /// Serve one request through this wrapper.
    ///
    /// The sequence itself names no operation TYPE ([`run_quoting`]): every operation of
    /// this service is served through this wrapper, so a body held inside this generic
    /// method would be compiled once per operation — and the operation behind the wrapper
    /// is reached through its own trait object, exactly as the service reaches this one.
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        run_quoting(
            self.quoting,
            &self.operation as &dyn ErasedOperation,
            svc,
            req,
            ctx,
        )
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// What [`QuotingSubmittedValues`] does with one request, with `quoting` standing for the
/// operation behind it and `operation` reached through its own trait object.
fn run_quoting<'r>(
    quoting: Quoting,
    operation: &'r dyn ErasedOperation,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> BoxFuture<'r, RtResponse> {
    Box::pin(async move {
        // The protocol is read, used and dropped inside this one statement:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the
        // await below would make this future non-`Send`. It is the protocol this
        // service SERVES with (`override_protocol`), so the re-read sees the same
        // body the operation's own sequence does.
        // The DESERIALIZATION layer first: a value the modelled member it is bound to
        // cannot be READ from never became a value, so no rule the model declares was
        // reached and the refusal is the protocol's own rather than a constraint
        // clause ([`super::unreadable_values`]).
        let unreadable = match svc.override_protocol() {
            Some(protocol) => super::unreadable_values::unreadable_value(
                quoting.read,
                protocol,
                quoting.input_schema,
                req,
            ),
            None => super::unreadable_values::unreadable_value(
                quoting.read,
                svc.definition().protocol(),
                quoting.input_schema,
                req,
            ),
        };
        if let Some(sentence) = unreadable {
            return super::unreadable_values::refusal_response(svc.definition(), req, &sentence);
        }
        let restated = match svc.override_protocol() {
            Some(protocol) => (quoting.restate)(protocol, req),
            None => (quoting.restate)(svc.definition().protocol(), req),
        };
        if let Some(Refusing { violations, restated, stated_here, lists }) = restated {
            // The ARN screen first: the member the operation being served addresses its
            // resource by, where that operation reads its ARN ahead of the request's
            // bounds, carrying a value that is not a well-formed ARN of the kind it
            // addresses, is the modelled `InvalidArn`, whatever modelled bound the same
            // value also falls outside of; every other operation's ARN member is
            // reported by that bound ([`super::arn_syntax`]). It is asked of EVERY
            // refusal this layer collected, not only of one whose clause it restates,
            // because the order the two are screened in is not a property of how a
            // clause renders.
            // Then the members that cannot be sent TOGETHER: what such a request broke is
            // that it sent the pair at all, so the rule is stated on the members it
            // carries and a legal value for one of them would be refused just the same —
            // which is why it outranks the clause about the value one of them holds
            // ([`super::member_combinations`]). The leaves are read only for a refusal
            // this stage could answer.
            let combination = match svc.override_protocol() {
                Some(protocol) => (quoting.combination)(protocol, req, &violations),
                None => (quoting.combination)(svc.definition().protocol(), req, &violations),
            };
            let stated =
                super::arn_syntax::invalid_arn_refusal(quoting.operation_name, &violations)
                    .or(combination)
                    .or_else(|| {
                        (restated || !stated_here.is_empty() || !lists.is_empty())
                            .then(|| {
                                super::validation::refused_including(
                                    &violations,
                                    &stated_here,
                                    &lists,
                                )
                            })
                            .flatten()
                    });
            if let Some(stated) = stated {
                return svc.definition().refusal_response(
                    ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
                    Some(stated),
                    req,
                );
            }
        }
        operation.run(svc, req, ctx).await
    })
}

/// The violations `req` earns from `Op`'s own modelled constraints, with the value half of
/// each clause put back as the request carried it — or `None` when the request breaks no
/// constraint at all.
///
/// Both restoring rules are applied to every violation, and each is a no-op for a clause
/// it is not about: the whole-value rule touches only a clause whose stored text IS the
/// framework's elision of the submitted value, and the collection rule only one whose
/// stored text is the walk's size summary of a collection. So the two cannot contend for
/// the same clause, and a refusal that earns one of each has both halves stated.
fn quoting_submitted_values<Op: Operation>(
    protocol: &dyn ::smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Refusing> {
    restated_violations(
        ::service_common::validation::refusing_violations_with_declared_echoes_over::<Op>(
            protocol,
            req,
            MAX_ECHO_POSITIONS,
        ),
        super::unenforced_patterns::violations_of::<Op>,
        ::service_common::validation::submitted_request_lists::<Op>,
        protocol,
        req,
    )
}

/// The clauses this service's own readers state for a constraint the framework's walk
/// cannot enforce, for one operation ([`super::unenforced_patterns`]).
type StatedHere =
    fn(&dyn ::smithy_server_runtime::ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// The lists one request carried, read against one operation's input schema
/// ([`::service_common::validation::submitted_request_lists`]).
type ReadLists = fn(
    &dyn ::smithy_server_runtime::ServerHttpProtocol,
    &RtRequest,
) -> super::validation::SubmittedLists;

/// [`quoting_submitted_values`]' own work: the violations `found` with the value half of
/// each clause put back, and the two further reads of the request a refusal may need —
/// each taken as a function of the operation rather than as its type, so one copy of this
/// body serves every operation of this service.
fn restated_violations(
    found: Vec<(Violation, ::service_common::validation::SubmittedEcho)>,
    stated_here: StatedHere,
    read_lists: ReadLists,
    protocol: &dyn ::smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Refusing> {
    if found.is_empty() {
        return None;
    }
    let mut restated = false;
    let mut violations: Vec<Violation> = Vec::with_capacity(found.len());
    for (violation, echo) in found {
        let quoted = quoting_the_whole_submitted_value(
            quoting_the_collection(violation.clone(), &echo),
            &echo,
        );
        if quoted.value != violation.value {
            restated = true;
        }
        violations.push(quoted);
    }
    // Whether any clause is about a collection's ELEMENT, which is the one clause that
    // quotes a value no violation carries (the whole list) — asked by the spelling the
    // framework's own walk reports such a position with
    // ([`::service_common::validation::list_of_element`]), so a refusal with no such
    // clause reads the request no second time.
    let collection_elements_reported = violations.iter().any(|violation| {
        ::service_common::validation::list_of_element(&violation.path).is_some()
    });
    Some(Refusing {
        violations,
        restated,
        // A constraint the walk cannot enforce is still a constraint of the request, and
        // this is the layer that can judge it: the clause is stated here so a member
        // outside both its bound and such a pattern is refused with both clauses
        // ([`super::unenforced_patterns`]).
        stated_here: stated_here(protocol, req),
        // A clause about a collection's ELEMENTS is stated at the collection member and
        // quotes the list the request carried, which no violation holds: it is read from
        // the request here, and only where such a clause is in the refusal at all.
        lists: match collection_elements_reported {
            true => read_lists(protocol, req),
            false => super::validation::SubmittedLists::new(),
        },
    })
}
