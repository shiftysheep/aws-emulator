// SPDX-License-Identifier: CC0-1.0

//! The `DryRun` flag a request carries, and the answer EC2 gives it ahead of performing the
//! request — read from the request itself, for the operations this emulator has not written.
//!
//! `DryRun` "checks whether you have the required permissions for the action, WITHOUT
//! ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the required
//! permissions, the error response is DryRunOperation. Otherwise, it is
//! UnauthorizedOperation" (the member's own doc, carried by every input shape that models
//! it). So the flag is a question about the CALLER, answered before the request is performed,
//! and the answer is one of two refusals: the `UnauthorizedOperation` half is the
//! authorization gate's ([`super::authorization`], asked ahead of every operation whether the
//! flag is set or not), and the permitted half is
//! [`crate::state::DRY_RUN_OPERATION`].
//!
//! ## Which half of the answer lives here
//!
//! An operation this emulator HAS written answers the flag itself, at the point its own
//! recorded contract puts it among the checks it makes — before it resolves what the request
//! names, after it, or before it reads the form of an id at all. That placement is a fact of
//! each operation and belongs in its handler.
//!
//! An operation this emulator has NOT written answers the scaffold's HTTP 501
//! `NotImplemented` ([`crate::scaffolded`]), which is the signal that no implementation read
//! the request and nothing was performed — and the flag's answer does not depend on the work
//! the operation would have done, only on the caller's permissions. So that 501 is replaced
//! here by the verdict EC2 gives the flag, which is what a client using `DryRun` as a
//! permission probe (a preflight, a `--dry-run` call) asks for: without it, every such probe
//! reads as a hard failure of the action rather than as the permission answer.
//!
//! A 501 is NOT always that signal, and the difference is the whole of this gate's judgement:
//! a handful of IMPLEMENTED operations answer the same 501 for a MEMBER of the request this
//! emulator holds no state for, where it is a statement about the request rather than about
//! the operation. Those operations are named in
//! [`OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED`] and their answers are left exactly as
//! the handler gave them: a request for work this emulator cannot perform must never read
//! "the request would have succeeded".
//!
//! Nothing else about such a call changes: the request was performed either way (not at all),
//! and the Region, authorization and fault-injection gates ahead of dispatch have already had
//! their say, so the verdict is only ever given to a caller those gates admitted.
//!
//! ## The other half: a probe the MODEL's own rules would have refused
//!
//! The flag is answered WITHOUT the request being made, so the values the request states for
//! its members are not checked against the rules the model declares for them — an enum
//! catalog, a `@range`, a `@length`, a `@pattern`, `@uniqueItems` — before the verdict is
//! given: a probe carrying such a value is answered the verdict, not the value's refusal. The
//! framework's own reader applies every one of those rules while it BUILDS the input, so by
//! the time a handler could answer the flag the call has already been refused; the verdict is
//! therefore stated for such a call here, at the one place that sees both the request and
//! what the framework answered ([`verdict_for_a_refused_probe`]).
//!
//! Two refusals stay in front of the verdict, because neither is a value held to a rule:
//!
//! * a member the request does not state AT ALL (`@required`), which leaves no request to
//!   probe — the refusal every operation of this service already answers for one, whether or
//!   not the flag is set;
//! * a value no member of its declared TYPE can hold, which is a refusal of the request's own
//!   form: the flag itself is read out of that request, so a request that cannot be read is
//!   answered for what cannot be read in it ([`super::integer_parameters`],
//!   [`super::blob_parameters`], screened before [`reading_an_input_that_declares_the_flag`]
//!   records the input as one whose probe can be answered).

use ::std::cell::Cell;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{Violation, ViolationKind};

use super::management_events;
use super::request_parameters::{request_parameters, MAX_PARAMETERS_READ};

/// The member name an ec2Query request carries the flag under, as the model spells the
/// member every operation that takes it declares (`DryRun`).
const DRY_RUN_PARAMETER: &str = "DryRun";

/// The one value of a Smithy `Boolean` that sets the flag. `DryRun=false` is not a dry run:
/// it is an ordinary call.
const SET: &str = "true";

/// The HTTP status the scaffold answers an operation nobody has written with
/// (`crate::scaffolded::Scaffolded::NotImplemented`): the status that says no implementation
/// read the request and nothing was performed.
const NOT_IMPLEMENTED_STATUS: u16 = 501;

/// The operations this crate HAS written whose handler can still answer that 501 ITSELF, for
/// a MEMBER of the request this emulator holds no state for — "AssociateRouteTable with a
/// public IPv4 pool", a `CreateVpcEndpoint` of a kind nothing serves, an IPv6 subnet.
///
/// For those the 501 is a statement about the REQUEST rather than about the operation, so the
/// flag is the handler's own to answer and this gate leaves their answers exactly as they are:
/// a request for work this emulator cannot perform must not read "the request would have
/// succeeded". Every other operation's 501 can only be the whole-operation scaffold.
///
/// Sorted, and kept honest by a census over this crate's own sources rather than by hand: an
/// operation whose file carries no `SCAFFOLDED, NOT IMPLEMENTED` marker and still names
/// `not_implemented` belongs here, which is what
/// `tests/all/dry_run_verdict_and_ordering.rs` asserts.
pub const OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED: &[&str] = &[
    "AssignPrivateIpAddresses",
    "AssociateRouteTable",
    "AssociateSubnetCidrBlock",
    "AssociateVpcCidrBlock",
    "CreateCapacityReservation",
    "CreateDefaultSubnet",
    "CreateNatGateway",
    "CreateNetworkInterface",
    "CreateRoute",
    "CreateSubnet",
    "CreateVpc",
    "CreateVpcEndpoint",
    "ModifySpotFleetRequest",
    "ModifyVpcEndpoint",
    "ReplaceRoute",
    "RequestSpotFleet",
    "RequestSpotInstances",
    "RunInstances",
    "UnassignPrivateIpAddresses",
];

/// Whether `request` sets the `DryRun` flag.
///
/// The parameters come out of the request's own list, read through the one walk every gate of
/// this front door takes over it ([`super::request_parameters`]) and bounded by the same
/// number, so this gate cannot read a request differently from the ones beside it.
#[must_use]
pub fn requested(request: &RtRequest) -> bool {
    request_parameters(request, MAX_PARAMETERS_READ)
        .any(|(name, value)| name == DRY_RUN_PARAMETER && value.eq_ignore_ascii_case(SET))
}

/// The verdict EC2 gives a `DryRun` request for an operation this emulator has not written,
/// or `None` when the request does not set the flag, when `answered` did not come from the
/// scaffold at all, or when `operation` is one whose own handler answers that 501 for a member
/// of the request ([`OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED`]).
///
/// The code, the status and the sentence are EC2's own
/// ([`crate::state::DRY_RUN_OPERATION`], [`crate::state::DRY_RUN_OPERATION_STATUS`],
/// [`crate::state::DRY_RUN_OPERATION_MESSAGE`]) — the same three a handler answers the flag
/// with, so one verdict is worded one way whichever side of dispatch states it. The envelope
/// is written through the framework's ec2Query error body and closed by the caller's
/// `stamp_envelope`, so it is shaped exactly like every other error of this service.
#[must_use]
pub fn verdict_for_unwritten_operation(
    request: &RtRequest,
    operation: &str,
    answered: &RtResponse,
) -> Option<RtResponse> {
    if answered.status().as_u16() != NOT_IMPLEMENTED_STATUS
        || OPERATIONS_WHOSE_HANDLER_ANSWERS_NOT_IMPLEMENTED.contains(&operation)
        || !requested(request)
    {
        return None;
    }
    verdict()
}

/// The verdict itself, as the caller reads it.
///
/// The code, the status and the sentence are EC2's own, and the envelope is written through
/// the framework's ec2Query error body, so one verdict is worded and shaped one way whichever
/// of the two gates above states it.
fn verdict() -> Option<RtResponse> {
    let body = ::aws_smithy_schema_server::query_error_body(
        true,
        crate::state::DRY_RUN_OPERATION,
        crate::state::DRY_RUN_OPERATION_MESSAGE,
    );
    let status =
        ::aws_smithy_runtime_api::http::StatusCode::try_from(crate::state::DRY_RUN_OPERATION_STATUS)
            .ok()?;
    // The AUDIT leg ([`management_events`]): what the layer in front held — the scaffold's
    // "not implemented", or the framework's refusal against a rule the model declares — is not
    // what this call was answered with, and a call answered the dry-run verdict WAS served,
    // exactly as one a handler answers the same verdict is. So the outcome recorded for it is
    // the code, the sentence and the status the caller really got.
    management_events::hold_refusal(
        crate::state::DRY_RUN_OPERATION,
        crate::state::DRY_RUN_OPERATION_MESSAGE,
        crate::state::DRY_RUN_OPERATION_STATUS,
        false,
    );
    Some(RtResponse::new(
        status,
        ::aws_smithy_types::body::SdkBody::from(body),
    ))
}

/// What this thread knows about the flag of the call it is serving: whether the input being
/// read declares the flag at all, and whether the framework refused the call against one of the
/// VALUE rules the model declares for its members.
#[derive(Debug, Clone, Copy, Default)]
struct Probed {
    /// The input shape this thread read declares `DryRun`, and the request could be read as
    /// that shape's members — so a probe of it is one this gate can answer.
    probeable: bool,
    /// The framework refused the call against a rule the model declares for a value the
    /// request stated.
    refused_against_a_value: bool,
}

thread_local! {
    /// What this thread knows about the flag of the call it is serving.
    ///
    /// # The invariant this rests on
    ///
    /// Its sides are one poll apart and nothing is awaited between them: the framework's
    /// sequence reads the request through [`super::Ec2QueryEnvelope::deserialize_input`], walks
    /// the value it built against the model's rules, and asks the service to word any violation
    /// it found, all without yielding (`smithy_server_runtime::run_operation_http`) — and the
    /// verdict is read back in the same run, around that dispatch.
    ///
    /// The run about to serve a call CLEARS the slot ([`forget_the_probed_input`]) before
    /// anything is dispatched, so an empty slot — which is what every call the framework did
    /// not refuse reads — answers the refusal exactly as it was answered before, never from
    /// another call's request.
    static PROBED: Cell<Probed> = const { Cell::new(Probed { probeable: false, refused_against_a_value: false }) };
}

/// Forget whatever this thread may still know about another call's flag, before a call is
/// served.
pub fn forget_the_probed_input() {
    PROBED.with(|slot| slot.set(Probed::default()));
}

/// Record whether `input_schema` — the input this thread is reading — declares the flag, so a
/// request that states `DryRun` for an operation whose input carries no such member is answered
/// for the parameter it stated rather than given a verdict.
///
/// Called where the request is read ([`super::Ec2QueryEnvelope::deserialize_input`]), AFTER the
/// screens that refuse a value no member of its declared type can hold: such a request is
/// refused for its own form, and this gate leaves that refusal alone.
pub fn reading_an_input_that_declares_the_flag(input_schema: &Schema) {
    let declares = input_schema
        .members()
        .iter()
        .any(|member| super::member_is_named(member, DRY_RUN_PARAMETER));
    PROBED.with(|slot| {
        let mut held = slot.get();
        held.probeable = declares;
        slot.set(held);
    });
}

/// Record that the framework refused this call against a rule the model declares for one of the
/// VALUES the request stated.
///
/// Called from the one seam the framework asks this service to word such a refusal at
/// ([`super::EmulatedService::override_refusal`]), whether or not this service has EC2's own
/// wording for it: what the verdict stands in front of is the refusal, not the wording.
///
/// A member the request states NO value for is not one of them ([`is_a_stated_value`]), and a
/// refusal that names one at all is that member's: a request the model's own rules find
/// INCOMPLETE is refused for what it left out, whether or not it carries the flag.
pub(super) fn refused_against_a_modelled_value(violations: &[Violation]) {
    if violations.is_empty() || !violations.iter().all(is_a_stated_value) {
        return;
    }
    PROBED.with(|slot| {
        let mut held = slot.get();
        held.refused_against_a_value = true;
        slot.set(held);
    });
}

/// Whether `violation` is about a VALUE the request stated, rather than about a member it left
/// out: every rule the model declares over a value is one
/// (`aws_smithy_schema_server::ViolationKind`), and an absent `@required` member is not.
fn is_a_stated_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

/// The verdict EC2 gives a `DryRun` request the framework refused against a rule the MODEL
/// declares for a value the request stated, or `None` when the request does not set the flag,
/// when its input declares no such member, or when the framework refused it for anything else.
///
/// The flag is answered without the request being made, so those values are never reached: a
/// probe carrying one outside its enum catalog, its `@range`, its `@length` or its `@pattern`
/// is answered the verdict rather than the value's refusal — where the same request without the
/// flag is refused for the value exactly as before.
#[must_use]
pub fn verdict_for_a_refused_probe(request: &RtRequest) -> Option<RtResponse> {
    let probed = PROBED.with(Cell::get);
    if !probed.probeable || !probed.refused_against_a_value || !requested(request) {
        return None;
    }
    verdict()
}
