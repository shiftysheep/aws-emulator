// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the constraint layer refused — and the one half of that
//! wording the layer itself cannot state: the value a clause about a COLLECTION is about.
//!
//! A constraint refusal of this service is the framework's envelope over one clause per
//! violation, each stating the value that was rejected, the member path it sat at and the
//! requirement it failed. The value is part of the rule rather than prose: it is the only
//! place the request's own input is reported back, so a client comparing it against what it
//! sent has to see its own bytes.
//!
//! The framework's constraint walk has no rendering for a COLLECTION. `@length` on a list or
//! a map is checked on the member itself, before the walk descends into the elements, and
//! what it stores on the violation is a SUMMARY of the size — `<n> items` for a list,
//! `<n> entries` for a map — which is not a value any caller sent. AWS states the collection
//! there: a list as `[<element>, …]`, a map as `{<key>=<value>, …}`. A map whose VALUES are
//! modelled STRUCTURES is stated the same way, over the keys the request sent and the form
//! the layer in front of this service prints such a value in
//! ([`super::map_length_clause`]), because no walk renders a value of that kind at all.
//!
//! A constraint the collection's ELEMENTS broke is stated at the collection too: the
//! framework reports one clause per offending element, at
//! `<collection>.<position>.member`, naming only the constraint that element broke, while
//! this service states ONE clause at `<collection>`, quoting the whole list and listing
//! every requirement the element shape declares.
//!
//! A constraint a MAP's VALUE SHAPE declares is the same rule on the other collection: the
//! framework checks it per ENTRY and reports it at that entry (`<map>.<key>`) with the one
//! constraint that value broke, while this service states ONE clause at `<map>`, quoting
//! the whole map and listing every requirement the value shape declares
//! (`Map value must satisfy constraint: [ … ]`). So one offending map is ONE validation
//! error however many of its entries, or of one value's constraints, were broken \u2014 the
//! sibling of the `Map keys must satisfy constraint: …` clause [`super::map_key_constraints`]
//! states for the one bound of such a map the walk ahead of it does not reach, its KEYS. That
//! clause is counted in the SAME envelope as the walk's own
//! ([`validation_error_message`]), because AWS counts every violation of one request
//! together. A map whose VALUE SHAPE the model marks `@sensitive` earns that clause too, with
//! the entries the request carried between its quotes
//! ([`QUOTING_THE_SUBMITTED_ENTRIES`], where what the marking decides is stated).
//!
//! One modelled requirement of this endpoint is not applied as the model writes it — the
//! `@length` maximum of an element of the provider-name list `UnlinkIdentity` takes — so a
//! request whose only fault is that bound is SERVED here rather than refused, and a clause
//! about such an element states the bound the value was really held to
//! ([`super::unapplied_element_bounds`], which owns both halves of that rule).
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, so neither value can be
//! recovered there. [`QuotingSubmittedValues`] is where they are: a per-operation wrapper,
//! which has the request and can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and the
//! submitted values come from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_mapped_echoes`, which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns
//! every bound on what one clause may quote), the clauses, the envelope and the restoring of
//! a quoted collection from the shared renderings of
//! `service_common::validation_message`, the sentences inside them from the framework's own
//! `Violation::message`, and the status and the envelope from the framework's refusal
//! channel.
//!
//! # The order a quoted collection is stated in
//!
//! A collection a clause embeds is stated in the order the TABLE holding it is walked, not
//! sorted and not in the order the request wrote it: the admissible values of an enumerated
//! type in ascending bucket of each value's string hash
//! (`service_common::validation_message::in_hashed_enum_order`), and a map's entries in
//! ascending bucket of each key's, two keys of one bucket in key order
//! (`service_common::submitted_collections::in_hashed_entry_order`). Both are the one shared
//! derivation of that hash at two table widths, so neither can drift from the other; what
//! this service chooses is that it states those orders at all.
//!
//! Neither order reads anything but the collection itself, so a clause a HANDLER of this
//! service words about a map it has already read states the same order as one restated here
//! (`crate::state::rendered_map`). What this wrapper is needed for is the ENTRIES: the
//! walk's own rendering of a map member is a summary of its size, so the entries are read
//! back from the request
//! (`service_common::submitted_collections::quoting_submitted_maps`, the shared restating
//! every bound on what one clause may quote still belongs to).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::past_the_walk::served_past_the_walk;
use service_common::query_error_envelope::with_request_id_header;
use service_common::submitted_collections::{
    in_hashed_entry_order, quoting_submitted_maps, stated_map_value_clauses_quoting, MapQuoting,
};
use service_common::validation::{
    refusing_violations_with_mapped_echoes_quoting_up_to, unanchored, SubmittedEcho,
    MAX_VIOLATIONS,
};
use service_common::validation_message::{
    aws_validation_clauses_over_collections_stating_quoting, aws_validation_refusal_with,
    envelope_over, in_hashed_enum_order, quoting_the_submitted_collection,
    quoting_the_whole_submitted_value,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service, Violation,
};

use super::clause_order::{in_recorded_clause_order, REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED};
use super::error_type_header::with_error_type_header;
use super::map_key_constraints::refused_map_key_clauses;
use super::map_length_clause::quoting_printed_map_entries;
use super::unapplied_element_bounds::{is_unapplied, stated_element_requirement};

/// The error code a constraint refusal of this service carries.
///
/// No operation of this service declares it, and that is the point: the refusal is the
/// protocol's, not one of the service's own modelled failures — see
/// `crate::service::EmulatedService::override_refusal`.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The largest `@length` maximum any member of this model declares: `PaginationKey`, the
/// token `ListIdentities` and `LookupDeveloperIdentity` page with
/// (`smithy_query(query="shape",shape="PaginationKey")`).
const LARGEST_DECLARED_LENGTH: usize = 65_535;

/// The largest single value one clause of this service quotes.
///
/// An AWS constraint clause quotes the value the request carried, and a value that BREAKS a
/// declared maximum is longer than that maximum — so a ceiling able to quote the refusal of
/// this model's largest member has to sit above [`LARGEST_DECLARED_LENGTH`]. Twice it, so a
/// value a little past the largest member's bound is quoted whole while one clause can never
/// carry request-sized content: a MODEL constant rather than a request-sized one. Past it the
/// framework's own elided rendering stands, which is the fail-safe direction.
pub(super) const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// What a clause stated at a MAP member of this service quotes of the map the request
/// carried: the entries the caller sent, values and all, up to [`MAX_QUOTED_VALUE`].
///
/// A map whose VALUE shape the model marks `@sensitive` is quoted the same way — this
/// endpoint's recorded refusal of a `Logins` token outside its bound states the map with that
/// token between its quotes — and the clause reaches ONE reader, the caller that sent it: an
/// AWS constraint clause reports the offending input back, and a caller recovers it from
/// between the two fixed halves around it. Nothing of the map is stored, logged or answered
/// anywhere else by this.
const QUOTING_THE_SUBMITTED_ENTRIES: MapQuoting = MapQuoting {
    held_to: MAX_QUOTED_VALUE,
    states_marked_maps: true,
    quotes_marked_values: true,
};

/// Whether the constraint walk refused this request for NOTHING but requirements this
/// endpoint does not apply ([`super::unapplied_element_bounds`]), so the request is one to
/// serve past that walk.
///
/// A request the walk found nothing wrong with is not one this layer serves — the framework's
/// own sequence answers it, walk and all — and a walk that filled its collecting bound
/// (`service_common::validation::MAX_VIOLATIONS`) may have stopped before a requirement this
/// service DOES apply, so a set at that bound is refused rather than served, which is the
/// fail-safe direction.
///
/// Stated over concrete values rather than inside the generic wrapper: an emulator links every
/// operation of every service at once, so a statement a generic body holds is compiled once per
/// operation that reaches it.
#[must_use]
fn only_unapplied_requirements(operation: &str, violations: &[(Violation, SubmittedEcho)]) -> bool {
    !violations.is_empty()
        && violations.len() < MAX_VIOLATIONS
        && violations
            .iter()
            .all(|(violation, echo)| is_unapplied(operation, violation, echo))
}

/// The message a constraint refusal carries: how many of the request's values failed, then
/// one clause per failure — each naming the member, the value the request gave it and the
/// requirement that value failed, so the caller can fix the request from the text alone.
///
/// Every part of it is a shared rendering: the envelope and the clauses are
/// `service_common::validation_message`'s (which takes them from the framework's own), a
/// `@pattern` is quoted as the EXPRESSION a value must match rather than as the model's
/// anchored literal (`service_common::validation::unanchored` — the anchors are what makes
/// it a whole-value match, which "must satisfy regular expression pattern" already says), an
/// enumerated type's value set is listed in the order the table of admissible values is
/// walked whatever order the model declares its members in
/// (`service_common::validation_message::in_hashed_enum_order`), a constraint broken by
/// a list's ELEMENTS is stated once at the list, and the clauses of ONE member are stated in
/// the order that operation states that member's requirements in ([`stated_order`]).
///
/// `quoted_collection` answers, for a member path a clause is stated at, the collection that
/// member held — the one value no violation carries. `None` from it states the clause
/// without a value, which is the fail-safe direction.
///
/// `map_value_clause` answers, for the path a violation about one of a MAP's VALUES sits at,
/// the clause stated at that map's member instead — the whole map as the value and the value
/// shape's whole declared set as the requirement — and `None` keeps the framework's own
/// per-entry clause.
///
/// `map_key_clauses` are the clauses about the one constraint class that walk never reports,
/// a map's KEYS ([`super::map_key_constraints`], which owns both the rule and the wording):
/// they are stated AFTER the walk's own, in ONE envelope with them, because AWS counts every
/// violation of one request together — a request breaking a map's `@length` and its key
/// shape's bounds at once is `2 validation errors detected`, not two refusals and not one
/// clause.
pub fn validation_error_message(
    operation: &str,
    violations: &[Violation],
    quoted_collection: impl Fn(&str) -> Option<String>,
    map_value_clause: impl Fn(&str) -> Option<String>,
    map_key_clauses: &[String],
    input_schema: &'static ::aws_smithy_schema::Schema,
) -> Option<String> {
    let stated: Vec<Violation> = stated_order(operation, violations);
    let mut clauses = aws_validation_clauses_over_collections_stating_quoting(
        &Refusal::Invalid(stated),
        &[input_schema],
        unanchored,
        quoted_collection,
        |path| stated_element_requirement(operation, path),
        map_value_clause,
    );
    // An identical clause is stated once, exactly as the shared renderer states one clause
    // for one offending member however many of its entries were reported.
    for clause in map_key_clauses {
        if !clauses.contains(clause) {
            clauses.push(clause.clone());
        }
    }
    envelope_over(&clauses)
}

/// The violations of one refusal of `operation` in the ORDER this service states its clauses
/// in: the members in the order the validating walk found them, and within one member the
/// order that operation states THAT member's requirements in ([`super::clause_order`], which
/// owns both orders). An enumerated type's value set is listed in the order the table of
/// admissible values is walked (`in_hashed_enum_order`).
///
/// Only the ORDER is this service's: each clause, its member path and its requirement stay the
/// framework's own.
fn stated_order(operation: &str, violations: &[Violation]) -> Vec<Violation> {
    let enumerated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    in_recorded_clause_order(operation, &enumerated)
        .into_iter()
        .cloned()
        .collect()
}

/// `violation` with the value half of its clause as AWS states one: the WHOLE value the
/// caller submitted where the framework's own walk elided it, and the collection the caller
/// submitted where that walk summarised one.
///
/// The framework's constraint walk cuts a long value off at a ceiling of its own and appends
/// a marker naming the value's byte count (`vendor/smithy-schema-server/src/constraints.rs`),
/// which is wire text AWS never emits: an AWS constraint clause quotes the value the request
/// carried, however long that value was, because that clause is the ONE place the offending
/// input is reported back and a caller recovers it from between the two fixed halves around
/// it. Both restorings are the tree's shared ones
/// (`service_common::validation_message`), and they are about DIFFERENT clauses — one about a
/// value the walk elided, the other about a collection it summarised — so each leaves the
/// other's alone.
///
/// A value the walk WITHHELD is left exactly as it wrote it — the members this service's model
/// declares `@sensitive`, a `Logins` entry's `IdentityProviderToken`
/// (`smithy_query(query="shape",shape="LoginsMap")`) among them — so a clause the walk reported
/// at such a member states the member and the requirement alone, which is the fail-safe
/// direction. Where this endpoint's recordings show the submitted value instead, the clause is
/// the one stated at the MAP that member sat in, which quotes the entries the request carried
/// ([`QUOTING_THE_SUBMITTED_ENTRIES`]) and supersedes this one.
fn quoted_value_half(violation: Violation, echo: SubmittedEcho) -> Violation {
    if violation.sensitive {
        return quoting_the_submitted_collection(violation, echo);
    }
    let whole = quoting_the_whole_submitted_value(violation, &echo);
    quoting_the_submitted_collection(whole, echo)
}

/// The refusal this service states for one the framework raised with no request at hand —
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal)'s seam,
/// which is handed the violations alone.
///
/// The same shared renderings as [`validation_error_message`], minus the one half that needs
/// the request: a clause about a collection states no value here rather than a summary the
/// caller never sent, and a constraint broken by a list's elements keeps the framework's own
/// per-element clause. `None` keeps the framework's whole wording.
pub fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<Violation> = stated_order(REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED, violations);
    aws_validation_refusal_with(&Refusal::Invalid(stated), unanchored)
}

/// One modelled operation of this service, served so that a refusal states the value the
/// request carried — and so that every response names the request it answers and the
/// exception it is refused with.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared
/// engine, and a request this wrapper does not refuse is handed to it untouched — so the
/// framework still owns the whole deserialize -> validate -> handle -> serialize sequence and
/// every status, shape and message it answers with.
///
/// The cost is DELIBERATE: an accepted request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation.
pub struct QuotingSubmittedValues<Op> {
    operation: Op,
    /// How this operation is served PAST the constraint walk, for the ONE operation of this
    /// service that has a requirement the endpoint does not apply as the model writes it
    /// ([`super::unapplied_element_bounds`]), and `None` for every other — whose requests the
    /// walk's own refusal always stands for.
    ///
    /// A function POINTER rather than a branch inside the body below: the three steps it names
    /// are generic in the operation's input type, so naming them here compiles them for the one
    /// operation that takes this pointer instead of for every operation of this service.
    served_past_the_walk: Option<ServedPastTheWalk<Op>>,
}

/// The three steps the framework's own sequence runs with the constraint walk left out, for
/// one operation of this service ([`served_past_the_walk`]).
type ServedPastTheWalk<Op> = for<'r> fn(
    &'r Op,
    &'r dyn Service,
    &'r RtRequest,
    &'r OperationContext<'r>,
) -> BoxFuture<'r, Option<RtResponse>>;

/// [`service_common::past_the_walk::served_past_the_walk`] as a value a wrapper can hold: the
/// one place the steps generic in `Op`'s input type are named, so they are compiled for the
/// operations that ASK to be served past the walk and for no others.
fn serving_past_the_walk<'r, Op: Operation + ErasedOperation>(
    operation: &'r Op,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> BoxFuture<'r, Option<RtResponse>> {
    Box::pin(served_past_the_walk::<Op>(operation, svc, req, ctx))
}

impl<Op> QuotingSubmittedValues<Op> {
    /// Wrap one operation, already constructed from the shared engine: every request the
    /// constraint walk refuses is refused, in this service's own wording.
    pub fn new(operation: Op) -> Self {
        Self {
            operation,
            served_past_the_walk: None,
        }
    }
}

impl<Op: Operation + ErasedOperation> QuotingSubmittedValues<Op> {
    /// Wrap the ONE operation whose requests the walk may refuse for a requirement this
    /// endpoint does not apply as the model writes it: such a request is SERVED, by the same
    /// three steps the framework's own sequence runs ([`super::unapplied_element_bounds`],
    /// which owns the rule and names that operation).
    pub fn serving_past_the_unapplied_bound(operation: Op) -> Self {
        Self {
            operation,
            served_past_the_walk: Some(serving_past_the_walk::<Op>),
        }
    }
}

/// What this layer decided about one request, before anything is awaited: the clauses it is
/// refused with, if any, and whether it is one to serve PAST the constraint walk.
struct StatedRefusal {
    /// The message a constraint refusal carries, and `None` for a request this layer does not
    /// refuse.
    message: Option<String>,
    /// The violations that message states, as the refusal channel renders them.
    violations: Vec<Violation>,
    /// Whether the walk found nothing but the one requirement this endpoint does not apply as
    /// the model writes it, so the request is served past that walk.
    serve_past_the_walk: bool,
}

/// How `operation` answers one request the collecting walk reported `refused` for: the whole
/// decision between that walk and the response, over the values it handed back.
///
/// Stated over concrete values rather than inside the generic wrapper that calls it — an
/// emulator links every operation of every service at once, so a body a generic function holds
/// is compiled once per operation that reaches it, and nothing here reads the operation's input
/// TYPE: the member paths, the request and the input schema are all it is about.
fn stated_refusal_of(
    operation: &str,
    input_schema: &'static ::aws_smithy_schema::Schema,
    req: &RtRequest,
    refused: Vec<(Violation, SubmittedEcho)>,
    submitted_lists: &::std::collections::HashMap<String, String>,
) -> StatedRefusal {
    // Whether the walk found nothing but the one requirement this endpoint does not apply as
    // the model writes it, judged over the violations exactly as the walk reported them — each
    // beside the value the request carried for it, which is what says whether the name is one
    // this endpoint admits.
    let unapplied_only = only_unapplied_requirements(operation, &refused);
    let (reported_violations, echoes): (Vec<Violation>, Vec<_>) = refused.into_iter().unzip();
    // A clause about a MAP member first: the walk's own rendering of such a member is a
    // summary of its SIZE, and the entries behind it are read back from the request in the
    // order the table holding them is walked. A clause about anything else is left for the
    // echo below, which is what carries a LIST.
    let quoted_maps = quoting_submitted_maps(reported_violations, req, in_hashed_entry_order);
    // The one map neither of those two states: a map whose VALUES are modelled structures,
    // which the shared restating reads as no map at all (a structure is not a value it
    // renders) and whose entries are stated in [`super::map_length_clause`] — the keys the
    // request sent, each against the value the layer in front of this service prints such a
    // structure as.
    let quoted_maps = quoting_printed_map_entries(quoted_maps, req);
    let violations: Vec<Violation> = quoted_maps
        .into_iter()
        .zip(echoes)
        .map(|(violation, echo)| quoted_value_half(violation, echo))
        .collect();
    // The constraint class that walk does not reach: a MAP's KEYS, judged against the key
    // shape's own bounds over the map the request carried ([`super::map_key_constraints`]).
    // Decided here so its clauses are counted in the SAME envelope as the walk's own, and so
    // that a request AWS refuses at admission never reaches the handler that would otherwise
    // serve it.
    let map_key_clauses = refused_map_key_clauses(operation, req);
    if unapplied_only && map_key_clauses.is_empty() {
        return StatedRefusal {
            message: None,
            violations,
            serve_past_the_walk: true,
        };
    }
    if violations.is_empty() && map_key_clauses.is_empty() {
        return StatedRefusal {
            message: None,
            violations,
            serve_past_the_walk: false,
        };
    }
    // A clause stated at a collection quotes the list that member held, which the collecting
    // walk recorded under the same member path; a clause about one of a MAP's VALUES is stated
    // at the map member, quoting the map the request carried in the same order every other
    // clause about one states — the entries as the request wrote them, a value the model marks
    // `@sensitive` included ([`QUOTING_THE_SUBMITTED_ENTRIES`]).
    let map_value_clauses = stated_map_value_clauses_quoting(
        &violations,
        req,
        &[input_schema],
        unanchored,
        in_hashed_entry_order,
        QUOTING_THE_SUBMITTED_ENTRIES,
    );
    let message = validation_error_message(
        operation,
        &violations,
        |member| submitted_lists.get(member).cloned(),
        |path| map_value_clauses.get(path).cloned(),
        &map_key_clauses,
        input_schema,
    );
    StatedRefusal {
        message,
        violations,
        serve_past_the_walk: false,
    }
}

/// `resp` as this service answers it: naming the request it answers and, when it is a
/// failure, the exception shape its body names. Both reports are idempotent, so a response
/// the definition's own renderers already named is left exactly as they wrote it.
fn reported(resp: RtResponse) -> RtResponse {
    with_error_type_header(with_request_id_header(resp))
}

impl<Op> ErasedOperation for QuotingSubmittedValues<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let (refused, submitted_lists) =
                refusing_violations_with_mapped_echoes_quoting_up_to::<Op>(
                    svc.definition().protocol(),
                    req,
                    MAX_QUOTED_VALUE,
                );
            // Everything between the walk and the two answers below is about the REQUEST and
            // not about the operation's input TYPE, so it is one body however many operations
            // reach it ([`stated_refusal_of`]) rather than one per operation: this crate is
            // linked into a binary carrying every operation of every service at once.
            let stated = stated_refusal_of(
                Op::NAME,
                Op::INPUT_SCHEMA,
                req,
                refused,
                &submitted_lists,
            );
            // The one modelled requirement this endpoint does not apply on the wire: a
            // request whose ONLY fault is that bound is SERVED, by the same three steps the
            // framework's own sequence runs with the walk between the read and the handler
            // left out ([`super::unapplied_element_bounds`], which owns the rule, and
            // `service_common::past_the_walk`, which owns the steps). A body no codec can
            // read names no values to judge and falls through to that sequence.
            if stated.serve_past_the_walk {
                if let Some(serve) = self.served_past_the_walk {
                    if let Some(served) = serve(&self.operation, svc, req, ctx).await {
                        return reported(served);
                    }
                }
            }
            if let Some(message) = stated.message {
                return reported(svc.definition().refusal_response(
                    aws_smithy_schema_server::ProtocolError::Invalid(stated.violations),
                    Some(Refused {
                        code: VALIDATION_EXCEPTION.to_string(),
                        message,
                    }),
                    req,
                ));
            }
            reported(self.operation.run(svc, req, ctx).await)
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it, so this service's anonymous credential exchange stays
    /// anonymous.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
