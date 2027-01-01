// SPDX-License-Identifier: CC0-1.0

//! What a request left UNSTATED about the shapes its operation's input is read into: every
//! `@required` member it omits, and every union-typed member it does not set exactly one
//! variant of.
//!
//! # The two gaps this closes
//!
//! A pre-handler refusal is worded from the violations the framework's own machinery finds
//! ([`crate::validation::refusing_violations`]), and both of these are found while the
//! request is READ rather than while the built value is walked — so the read stops at the
//! first one and the refusal states only that one:
//!
//! * a `@required` member the request omits is raised by the generated
//!   `DeserializableStruct::deserialize`, which assembles its fields in declaration order
//!   and returns `SerdeError::MissingMember` at the first slot nothing filled. Every member
//!   after it, and every later element of a list whose elements each carry required members,
//!   is never looked at. AWS states ONE CLAUSE PER VIOLATION — a batch whose second entry
//!   omits one member and whose third omits another is refused with both clauses, which is
//!   the only thing that says WHICH entry was malformed.
//! * a union member the request sets other than exactly once is not a constraint at all:
//!   the generated union read takes the last variant the request stated and fails, with an
//!   error carrying no violation, when it stated none. So a request that sets both variants
//!   is read as if it had set one, and a request that sets neither is refused in an envelope
//!   the service never chose.
//!
//! # How they are found
//!
//! [`unstated_members`] drives the operation's OWN generated input type over the request
//! through [`Reading`], a deserializer that is the protocol's own at every leaf and adds two
//! things at the containers it passes through:
//!
//! * it keeps the dotted member path of the position being read, spelled by
//!   [`aws_smithy_schema_server::constraints::path`] — the same speller the deserializer and
//!   the constraint walk use, so a position this reports and one they report are the same
//!   text;
//! * where the request omitted a member an EARLIER read already reported as required, it
//!   supplies a placeholder ([`Supplying`]) so the read carries on past it and reaches the
//!   next one. The read is repeated, each pass supplying every member reported so far, until
//!   it completes or stops making progress — so the members collected are exactly the ones
//!   the framework's own reads would have raised, one per pass, and nothing here decides for
//!   itself whether a member is required.
//!
//! The values [`Supplying`] hands back are never used by the absence passes: that walk is
//! run for the PATHS it collects and its built input is dropped. That is also why a
//! placeholder cannot make a request pass — this walk refuses nothing and serves nothing; the
//! service's own refusal path reads the request again through the framework's unmodified
//! sequence.
//!
//! # The request that breaks one rule of each kind
//!
//! Absence is found while a request is READ and a value outside a declared bound while the
//! BUILT input is walked, so a request that omits a required member has no built input at all
//! and its out-of-bounds values are never looked for: the refusal states the absence alone,
//! and the caller that fixes it is refused again for a value that was already outside its
//! bound. [`stating_every_violation`] closes that with the same placeholders — the request is
//! read once more with every omitted member supplied, so the walk reaches the values the
//! caller DID send, and what it finds at a supplied position is dropped as the placeholder's
//! own rather than the caller's.
//!
//! # Where a service wires it in
//!
//! The walk needs the REQUEST, and the seam a service words its refusals in
//! (`Service::override_refusal`) is handed the violations alone — so the members behind the
//! first absence cannot be found there. [`StatingEveryAbsence`] is that wiring, once: one
//! wrapper per modelled operation, handed back from `Service::override_operation`, which
//! asks this walk only where the framework's own collecting walk reported exactly one
//! absence and otherwise delegates the request untouched.
//!
//! # The bounds this states
//!
//! One pass per omitted member, so the passes are bounded by
//! [`crate::validation::MAX_VIOLATIONS`], the most violations one refusal states — and the
//! positions read ACROSS those passes are bounded by [`MAX_REREAD_POSITIONS`], so what one
//! request can spend here is a product of two constants rather than the pass count times a
//! body the caller sized. The passes are separated by a yield point, so a timeout, a
//! cancellation or a graceful shutdown lands between two of them. The placeholder subtree a
//! supplied structure member needs is bounded by [`SUPPLIED_NODES`] positions, so a model
//! whose shapes nest into one another cannot make one pass unbounded; a subtree cut short by
//! that budget leaves a member unfilled, the next pass makes no progress and the walk stops
//! with what it has.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_runtime_api::http::Response as RtResponse;
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeDeserializer};
use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use aws_smithy_schema_server::ProtocolError;
use aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation,
    OperationContext, Refusal, ServerHttpProtocol, Service,
};

use crate::validation::Echoes;

/// The most placeholder positions one pass may write while supplying the members earlier
/// passes reported. A member whose target shape reaches itself, directly or through another
/// shape, has no finite subtree, so the budget — and not the model — is what ends the fill.
const SUPPLIED_NODES: usize = 512;

/// The most member positions this walk reads ACROSS every pass of one request.
///
/// The pass COUNT is bounded on its own ([`crate::validation::MAX_VIOLATIONS`]), but that
/// bounds only one factor: each pass re-reads the whole request, so without this the work
/// one request costs would be that count TIMES a body whose size the caller chose. This is
/// the other factor, so the product of the two is a product of two constants: a request
/// large enough to spend the whole allowance in its first passes gets no further ones, and
/// is refused with the absences those passes did find. 8192 positions is far above the
/// member count of any input shape a model of this tree declares, so no ordinary request
/// reaches it.
const MAX_REREAD_POSITIONS: usize = 8_192;

/// What one request left unstated about the shapes it is read into.
#[derive(Debug, Default)]
pub struct Unstated {
    /// The dotted member path of every `@required` member the request omitted, in the order
    /// the read reaches them: the spelling a clause states a position with
    /// (`entries.2.member.detailType`).
    pub omitted: Vec<String>,
    /// The Smithy MEMBER NAME of every union-typed member the request did not set exactly
    /// one variant of — as the model spells it, since the member name is what a refusal of
    /// the union's arity names.
    pub unions: Vec<String>,
    /// The same union-typed members, each with the POSITION it sits at and the variants the
    /// request stated there — what a refusal that points at the offending union needs and
    /// the member name alone cannot carry.
    pub arities: Vec<UnionArity>,
}

/// One union-typed member a request set other than exactly once: where it sits, and which of
/// its variants the request stated there.
#[derive(Debug, Clone)]
pub struct UnionArity {
    /// The dotted member path of the union-typed member, spelled by
    /// [`aws_smithy_schema_server::constraints::path`] — the same speller the deserializer
    /// and the constraint walk use, so a position this reports and one they report are the
    /// same text.
    pub path: String,
    /// The Smithy member name of that member, as the model spells it.
    pub member: String,
    /// The variant member names the request stated, in the order the read reached them and
    /// each named once however often the request repeated it. Empty where the request set
    /// none.
    pub stated: Vec<String>,
}

/// What `req` left unstated about `O`'s input shapes.
///
/// Both lists are empty for a request that states every required member and exactly one
/// variant of every union it carries, and for a request this walk could not read at all (a
/// body outside the protocol's own grammar), which the framework answers itself.
///
/// ASYNC because it is driven from the request-handling path and does bounded but repeated
/// work: the passes are separated by a yield point, so a request timeout, a cancellation or
/// a graceful shutdown lands between two passes rather than only after the last one. What
/// one request may spend here is bounded twice over — [`crate::validation::MAX_VIOLATIONS`]
/// passes and [`MAX_REREAD_POSITIONS`] positions across all of them — so neither the number
/// of re-reads nor their total size is chosen by the caller.
pub fn unstated_members<'r, O: Operation>(
    protocol: &'r dyn ServerHttpProtocol,
    req: &'r RtRequest,
) -> impl ::std::future::Future<Output = Unstated> + 'r {
    // The LOOP is not generic in the operation: only the pass itself is (it builds `O::Input`
    // from `O::INPUT_SCHEMA`), and it travels as a function pointer. One body of the walk —
    // its state machine, its vectors and its yield point — is then compiled for the whole
    // workspace instead of one per operation of every service that reaches it, which is the
    // same saving the sibling `walked!` macro makes for the violation walk
    // (`crate::validation`). This forwarder is deliberately NOT an `async fn`: an async fn
    // generic in the operation would have a state machine of its own per operation, holding
    // nothing but this call, so it hands the shared walk's future straight back instead.
    unstated_members_through(protocol, req, one_pass::<O>)
}

/// The pass of [`unstated_members`] over one request, as the loop drives it: the operation's
/// own read, with the members an earlier pass found absent supplied.
type OnePass = fn(&dyn ServerHttpProtocol, &RtRequest, &[String]) -> Option<Pass>;

/// [`unstated_members`]'s walk, with the per-operation read handed in rather than named by a
/// type parameter, so this body exists ONCE.
async fn unstated_members_through(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    pass_of: OnePass,
) -> Unstated {
    let mut omitted: Vec<String> = Vec::new();
    let mut unions: Vec<String> = Vec::new();
    let mut arities: Vec<UnionArity> = Vec::new();
    let mut positions = 0usize;
    while omitted.len() < crate::validation::MAX_VIOLATIONS {
        // One pass, whose deserializer and built input are both dropped before it returns,
        // so nothing of the request is held across the yield below.
        let Some(pass) = pass_of(protocol, req, &omitted) else {
            return Unstated {
                omitted,
                unions,
                arities,
            };
        };
        positions = positions.saturating_add(pass.positions);
        // The union arity is decided by the FIRST pass, which reads the request as the
        // caller sent it; a later pass reads the same body with placeholders in it and
        // cannot see a different set.
        if omitted.is_empty() {
            unions = pass.unions;
            arities = pass.arities;
        }
        match pass.missing {
            // Nothing left to find: either the read completed with every member an earlier
            // pass reported supplied, or it failed for another reason — which the
            // framework's own walk words.
            None => {
                return Unstated {
                    omitted,
                    unions,
                    arities,
                }
            }
            // A member UNDER one this pass already supplied is a position the placeholder
            // created rather than one the caller omitted, and no progress besides.
            Some(member_name) if supplied_already(&member_name, &omitted) => {
                return Unstated {
                    omitted,
                    unions,
                    arities,
                }
            }
            Some(member_name) => omitted.push(member_name),
        }
        // The allowance for re-reading THIS request, spent: what the passes so far found is
        // what the refusal states.
        if positions >= MAX_REREAD_POSITIONS {
            return Unstated {
                omitted,
                unions,
                arities,
            };
        }
        ::tokio::task::yield_now().await;
    }
    Unstated {
        omitted,
        unions,
        arities,
    }
}

/// What one pass over the request found.
struct Pass {
    /// The dotted path of the required member the read stopped at, and `None` when the read
    /// completed or failed for another reason.
    missing: Option<String>,
    /// The union members this pass found set other than exactly once.
    unions: Vec<String>,
    /// The same members, each with its position and the variants the request stated there.
    arities: Vec<UnionArity>,
    /// How many member positions this pass read, which is what it cost.
    positions: usize,
}

/// One pass over `req`, supplying the members `supplied` names, or `None` when the protocol
/// could not read the request at all.
///
/// The ONLY thing about the operation is the read, which travels as
/// [`crate::validation::ReadInput`] — the function pointer that module already instantiates
/// for this input type ([`crate::validation::read_input`] says why one per type is the
/// budget). So the pass itself is one body for every operation of every service rather than
/// one per operation, which is what keeps a binary linking every service of this workspace
/// from carrying this walk once per wrapped operation.
fn one_pass<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    supplied: &[String],
) -> Option<Pass> {
    one_pass_read(
        crate::validation::read_input::<O::Input>,
        O::INPUT_SCHEMA,
        protocol,
        req,
        supplied,
    )
}

/// [`one_pass`] with the read handed over, so nothing in this body is about the input type.
///
/// Holds nothing of the request when it returns: the deserializer and the input it built are
/// both dropped here, which is what lets the caller await between passes.
fn one_pass_read(
    read: crate::validation::ReadInput,
    schema: &Schema,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    supplied: &[String],
) -> Option<Pass> {
    let (walk, read) = one_reading(read, schema, protocol, req, supplied)?;
    let missing = match read {
        Err(SerdeError::MissingMember { member_name }) => Some(member_name),
        _ => None,
    };
    Some(Pass {
        missing,
        unions: walk.unions.into_inner(),
        arities: walk.arities.into_inner(),
        positions: walk.positions.get(),
    })
}

/// What one read of a request through [`Reading`] yields: what the walk recorded about the
/// positions it passed through, and what the read itself returned — the built input, or the
/// failure the read stopped at.
type OneReading = (Walk, Result<Box<dyn SerializableStruct>, SerdeError>);

/// ONE read of `req` through [`Reading`], with a placeholder supplied at every member
/// `supplied` names: what the walk recorded about the positions it passed through, and what
/// the read itself returned.
///
/// `None` when the protocol could not hand the request over as a readable body at all, which
/// is the framework's own failure and states nothing about a member. The deserializer is
/// dropped before this returns; the input the read built is not, so a caller that validates
/// it can.
fn one_reading(
    read: crate::validation::ReadInput,
    schema: &Schema,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    supplied: &[String],
) -> Option<OneReading> {
    let mut inner = protocol.deserialize_input(req, schema).ok()?;
    let walk = Walk {
        supplied: supplied.iter().cloned().collect(),
        unions: RefCell::new(Vec::new()),
        arities: RefCell::new(Vec::new()),
        positions: Cell::new(0),
    };
    let read = {
        let mut reading = Reading::root(&mut *inner, &walk);
        read(&mut reading)
    };
    drop(inner);
    Some((walk, read))
}

/// `violations` with EVERY omitted required member stated, each at the position the walk
/// spells for it, where the read could only report the first one at the position its own
/// unwinding spelled.
///
/// A no-op unless the framework's walk reported exactly one absence and this walk found
/// members of its own: anything else — a value outside a constraint, a request neither could
/// read — keeps the framework's own violations exactly as they were reported. A walk that
/// agrees the one absence is the only one still answers THIS walk's path for it, which is the
/// one that names every container the member sits inside, the variant of a union among them.
#[must_use]
pub fn stating_every_absence(violations: Vec<Violation>, omitted: &[String]) -> Vec<Violation> {
    if omitted.is_empty() || !worth_walking_absences(&violations) {
        return violations;
    }
    omitted.iter().map(|path| absence(path.clone())).collect()
}

/// `violations` with every omitted required member stated AND every VALUE constraint the
/// same request broke — the two classes a read that stopped at the first absence cannot
/// report together.
///
/// Why both halves need one walk: absence is raised while the request is READ and a value
/// outside a bound is found while the BUILT input is walked, so a request that omits a
/// required member leaves no built input at all and its value violations are never looked
/// for — the refusal states the absence alone, the caller fixes that member, re-sends, and
/// is refused again for a value that was already outside its bound. Here the request is read
/// once more with every omitted member supplied ([`Supplying`], the same placeholders the
/// absence passes use), so the walk reaches the values the caller DID send: what it finds at
/// a supplied position is a fact about the placeholder rather than about the request and is
/// dropped, and everything else is stated beside the absences.
///
/// A no-op unless the framework's walk reported exactly the one absence a stopped read
/// produces: a value outside a constraint, several violations, or a request neither walk
/// could read keeps the framework's own violations exactly as they were reported. The order
/// the clauses are stated in stays the caller's ([`crate::validation_message`] words them),
/// and the list is bounded by [`crate::validation::MAX_VIOLATIONS`], the same count the
/// framework's own walk stops collecting at.
#[must_use]
pub fn stating_every_violation<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    violations: Vec<Violation>,
    omitted: &[String],
) -> Vec<Violation> {
    if omitted.is_empty() || !worth_walking_absences(&violations) {
        return violations;
    }
    // Only the READ is per operation, and it is the one `crate::validation` already
    // instantiates for this input type, so stating both classes costs no second body per
    // operation (`crate::validation::read_input` says why that matters).
    stated_in_full(
        protocol,
        req,
        O::INPUT_SCHEMA,
        crate::validation::read_input::<O::Input>,
        omitted,
    )
}

/// [`stating_every_violation`]'s answer: a clause's worth for every member `omitted` names,
/// then the value constraints the request broke, bounded the way the framework's own walk
/// bounds one refusal.
fn stated_in_full(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &Schema,
    read: crate::validation::ReadInput,
    omitted: &[String],
) -> Vec<Violation> {
    let mut stated: Vec<Violation> = omitted.iter().map(|path| absence(path.clone())).collect();
    stated.extend(values_outside_constraints(
        protocol, req, schema, read, omitted,
    ));
    stated.truncate(crate::validation::MAX_VIOLATIONS);
    stated
}

/// Every VALUE the request carried that is outside its member's declared constraints, found
/// by reading the request with the members `omitted` names supplied so the read completes.
///
/// A violation AT or UNDER a supplied position is dropped: the value there is the
/// placeholder's, not the caller's, and that member is already stated as the absence it is.
/// One pass, so what this costs is one more read of the same request — the same bound the
/// absence passes are held to, and paid only by a request that already broke a requirement.
fn values_outside_constraints(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &Schema,
    read: crate::validation::ReadInput,
    omitted: &[String],
) -> Vec<Violation> {
    let Some((_, read)) = one_reading(read, schema, protocol, req, omitted) else {
        return Vec::new();
    };
    let Ok(built) = read else {
        return Vec::new();
    };
    crate::validation::violations_of_built_input(&*built, schema)
        .into_iter()
        .filter(|violation| !supplied_already(&violation.path, omitted))
        .collect()
}

/// Whether a walk over the request could add anything to `violations`.
///
/// Only two cases: exactly ONE absence, which is where the read stopped and so the only set
/// [`stating_every_absence`] can extend, and NO violation at all, where a union whose arity
/// is broken is what the walk can still find — the arity is no constraint, so it appears in
/// no violation list, and it cannot be settled from the input schema either, because a
/// member schema carries its member's NAME rather than its target shape. A request with two
/// violations, or with one that is not an absence, is already stated in full and is answered
/// without the walk.
///
/// The question for a gate whose whole answer is a list of [`Violation`]s is
/// [`worth_walking_absences`]: the empty set is worth walking only for a gate that also
/// answers what no violation can carry.
#[must_use]
pub fn worth_walking(violations: &[Violation]) -> bool {
    violations.is_empty() || worth_walking_absences(violations)
}

/// Whether a walk over the request could add anything to `violations` for a gate that states
/// VIOLATIONS alone: exactly ONE absence, which is where a read that stopped at the first
/// missing member hides the rest, and so the only set [`stating_every_absence`] and
/// [`stating_every_violation`] extend.
///
/// The guard such a gate asks, so that none of them restates it: a request with two
/// violations, or with one that is not an absence, is already stated in full, and a request
/// that breaks no rule hides nothing behind any absence and is never read a second time at
/// all — the only thing the walk can find for a request with no violation is the arity of a
/// union member, which no violation carries and which only a gate with an answer of its own
/// for it ([`FurtherRefusal`]) asks about ([`worth_walking`]).
#[must_use]
pub fn worth_walking_absences(violations: &[Violation]) -> bool {
    match violations {
        [only] => only.kind == ViolationKind::MissingRequiredMember,
        _ => false,
    }
}

/// The violation of a member the request omitted: the path it sits at, and no value, since
/// an absent member has none to echo.
fn absence(path: String) -> Violation {
    Violation {
        path,
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    }
}

/// Whether `path` names a position a pass already supplied a placeholder at, or one INSIDE
/// such a position — a member of a structure this walk made up, which no caller omitted.
fn supplied_already(path: &str, omitted: &[String]) -> bool {
    omitted
        .iter()
        .any(|supplied| path == supplied || path.starts_with(&format!("{supplied}.")))
}

/// The state one pass of the walk shares across every nesting level it opens.
struct Walk {
    /// The member paths this pass supplies a placeholder at.
    supplied: HashSet<String>,
    /// The union members found set other than exactly once, in walk order.
    unions: RefCell<Vec<String>>,
    /// The same members, each with its position and the variants the request stated there.
    arities: RefCell<Vec<UnionArity>>,
    /// How many member positions this pass has read, which is what the pass costs and what
    /// [`MAX_REREAD_POSITIONS`] is spent out of.
    positions: Cell<usize>,
}

impl Walk {
    /// Record one more member position read.
    fn read_a_position(&self) {
        self.positions.set(self.positions.get().saturating_add(1));
    }
}

/// The deserializer the request is read with: the protocol's own at every leaf, keeping the
/// path of the position it reads and supplying the members [`Walk::supplied`] names.
struct Reading<'a, 'w> {
    inner: &'a mut dyn ShapeDeserializer,
    walk: &'w Walk,
    /// The dotted path of this position, empty at the input shape itself.
    at: String,
    /// The Smithy member name of this position, empty at the input shape itself.
    member: String,
}

impl<'a, 'w> Reading<'a, 'w> {
    /// The reader of the operation's input shape, at the root of the path.
    fn root(inner: &'a mut dyn ShapeDeserializer, walk: &'w Walk) -> Self {
        Self {
            inner,
            walk,
            at: String::new(),
            member: String::new(),
        }
    }
}

impl ShapeDeserializer for Reading<'_, '_> {
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let at = self.at.clone();
        let walk = self.walk;
        let variants = matches!(schema.shape_type(), ShapeType::Union);
        let stated: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        // The variant names in the order the read reached them, which the HASH SET above
        // cannot carry: a refusal of a union's arity names the variants the request stated,
        // and a set has no order to name them in.
        let names: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let outcome = self.inner.read_struct(schema, &mut |member, inner| {
            walk.read_a_position();
            let at_member = member_path(&at, member);
            stated.borrow_mut().insert(at_member.clone());
            let name = member.member_name().unwrap_or_default().to_string();
            if variants {
                let mut names = names.borrow_mut();
                if !names.contains(&name) {
                    names.push(name.clone());
                }
            }
            let mut nested = Reading {
                inner,
                walk,
                at: at_member,
                member: name,
            };
            within_variant(consumer(member, &mut nested), variants, member)
        });
        let stated = stated.into_inner();
        // "Exactly one variant must be set" is the rule a discriminated union carries, and
        // the request states its variants the way it states a structure's members — so the
        // count the read saw here is the arity, whether the read then succeeded or not.
        if variants && stated.len() != 1 {
            walk.unions.borrow_mut().push(self.member.clone());
            walk.arities.borrow_mut().push(UnionArity {
                path: at.clone(),
                member: self.member.clone(),
                stated: names.into_inner(),
            });
        }
        outcome?;
        // The members this pass supplies: reported as required by an earlier pass, so the
        // read goes on past them instead of stopping at the first one again.
        for member in schema.members() {
            let at_member = member_path(&at, member);
            if stated.contains(&at_member) || !walk.supplied.contains(&at_member) {
                continue;
            }
            let budget = Cell::new(SUPPLIED_NODES);
            consumer(member, &mut Supplying { budget: &budget })?;
        }
        Ok(())
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let at = self.at.clone();
        let member = self.member.clone();
        let walk = self.walk;
        // The 1-based position of the element being read, counted the way the generated
        // read counts it: every `read_list` calls the consumer once per element, in order.
        let position = Cell::new(0usize);
        self.inner.read_list(schema, &mut |inner| {
            walk.read_a_position();
            position.set(position.get() + 1);
            let mut nested = Reading {
                inner,
                walk,
                at: joined(&at, &path::element(position.get())),
                member: member.clone(),
            };
            consumer(&mut nested)
        })
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let at = self.at.clone();
        let member = self.member.clone();
        let walk = self.walk;
        self.inner.read_map(schema, &mut |key, inner| {
            walk.read_a_position();
            let entry = joined(&at, &path::entry(&key));
            let mut nested = Reading {
                inner,
                walk,
                at: entry,
                member: member.clone(),
            };
            consumer(key, &mut nested)
        })
    }

    fn read_boolean(&mut self, schema: &Schema) -> Result<bool, SerdeError> {
        self.inner.read_boolean(schema)
    }

    fn read_byte(&mut self, schema: &Schema) -> Result<i8, SerdeError> {
        self.inner.read_byte(schema)
    }

    fn read_short(&mut self, schema: &Schema) -> Result<i16, SerdeError> {
        self.inner.read_short(schema)
    }

    fn read_integer(&mut self, schema: &Schema) -> Result<i32, SerdeError> {
        self.inner.read_integer(schema)
    }

    fn read_long(&mut self, schema: &Schema) -> Result<i64, SerdeError> {
        self.inner.read_long(schema)
    }

    fn read_float(&mut self, schema: &Schema) -> Result<f32, SerdeError> {
        self.inner.read_float(schema)
    }

    fn read_double(&mut self, schema: &Schema) -> Result<f64, SerdeError> {
        self.inner.read_double(schema)
    }

    fn read_big_integer(&mut self, schema: &Schema) -> Result<BigInteger, SerdeError> {
        self.inner.read_big_integer(schema)
    }

    fn read_big_decimal(&mut self, schema: &Schema) -> Result<BigDecimal, SerdeError> {
        self.inner.read_big_decimal(schema)
    }

    fn read_string(&mut self, schema: &Schema) -> Result<String, SerdeError> {
        self.inner.read_string(schema)
    }

    fn read_blob(&mut self, schema: &Schema) -> Result<Blob, SerdeError> {
        self.inner.read_blob(schema)
    }

    fn read_timestamp(&mut self, schema: &Schema) -> Result<DateTime, SerdeError> {
        self.inner.read_timestamp(schema)
    }

    fn read_document(&mut self, schema: &Schema) -> Result<Document, SerdeError> {
        self.inner.read_document(schema)
    }

    fn is_null(&self) -> bool {
        self.inner.is_null()
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.inner.read_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.inner.container_size()
    }
}

/// The deserializer a SUPPLIED member is read through: it reads nothing of the request and
/// hands back a placeholder of the member's modelled kind, so the read carries on past a
/// member an earlier pass already reported.
///
/// Every value it produces is thrown away with the input it was built into (see the module
/// header). A structure is filled member by member so a shape nested under the supplied one
/// raises no absence of its own; the fill is bounded by `budget`, which the whole subtree
/// shares.
struct Supplying<'b> {
    budget: &'b Cell<usize>,
}

impl Supplying<'_> {
    /// Whether one more placeholder position fits the budget, charging it when it does.
    fn charged(&self) -> bool {
        match self.budget.get() {
            0 => false,
            left => {
                self.budget.set(left - 1);
                true
            }
        }
    }
}

impl ShapeDeserializer for Supplying<'_> {
    /// Every member the shape declares, each supplied in turn — including the variants of a
    /// union, whose generated read keeps the last one it is handed.
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        for member in schema.members() {
            if !self.charged() {
                return Ok(());
            }
            consumer(
                member,
                &mut Supplying {
                    budget: self.budget,
                },
            )?;
        }
        Ok(())
    }

    /// A collection with no elements: a placeholder states nothing the caller sent, and an
    /// element of its own would carry its own required members.
    fn read_list(
        &mut self,
        _schema: &Schema,
        _consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        Ok(())
    }

    /// A map with no entries, for the reason [`Supplying::read_list`] gives.
    fn read_map(
        &mut self,
        _schema: &Schema,
        _consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        Ok(())
    }

    fn read_boolean(&mut self, _schema: &Schema) -> Result<bool, SerdeError> {
        Ok(false)
    }

    fn read_byte(&mut self, _schema: &Schema) -> Result<i8, SerdeError> {
        Ok(0)
    }

    fn read_short(&mut self, _schema: &Schema) -> Result<i16, SerdeError> {
        Ok(0)
    }

    fn read_integer(&mut self, _schema: &Schema) -> Result<i32, SerdeError> {
        Ok(0)
    }

    fn read_long(&mut self, _schema: &Schema) -> Result<i64, SerdeError> {
        Ok(0)
    }

    fn read_float(&mut self, _schema: &Schema) -> Result<f32, SerdeError> {
        Ok(0.0)
    }

    fn read_double(&mut self, _schema: &Schema) -> Result<f64, SerdeError> {
        Ok(0.0)
    }

    fn read_big_integer(&mut self, _schema: &Schema) -> Result<BigInteger, SerdeError> {
        Ok(BigInteger::default())
    }

    fn read_big_decimal(&mut self, _schema: &Schema) -> Result<BigDecimal, SerdeError> {
        Ok(BigDecimal::default())
    }

    fn read_string(&mut self, _schema: &Schema) -> Result<String, SerdeError> {
        Ok(String::new())
    }

    fn read_blob(&mut self, _schema: &Schema) -> Result<Blob, SerdeError> {
        Ok(Blob::new(Vec::new()))
    }

    fn read_timestamp(&mut self, _schema: &Schema) -> Result<DateTime, SerdeError> {
        Ok(DateTime::from_secs(0))
    }

    fn read_document(&mut self, _schema: &Schema) -> Result<Document, SerdeError> {
        Ok(Document::Null)
    }

    /// A supplied member stands in for one the request omitted, so it reads as a value that
    /// is THERE: a reader that called itself null would have the generated read skip it and
    /// raise the very absence this is supplying past.
    fn is_null(&self) -> bool {
        false
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        Ok(())
    }

    fn container_size(&self) -> Option<usize> {
        Some(0)
    }
}

/// A read that failed inside the VARIANT of a union, named by the variant it failed inside.
///
/// Every other container names itself as a failure travels out of it — the generated
/// structure read, the list read and the map read each prepend their own segment
/// (`aws_smithy_schema_server::within_member` and its siblings), which is what makes an
/// absent member report its whole trail from the operation input inwards. A union's read is
/// the one that prepends nothing, so a member absent from the shape a variant targets would
/// be reported one segment short, at a position no request body carries
/// (`<union member>.<member>` for what the caller sent as
/// `<union member>.<variant>.<member>`). The segment is pushed here, where the variant being
/// read is the one thing known, so the path this walk collects places exactly where the
/// request wrote the value.
///
/// Only a failure that CARRIES a path is re-rooted (`within_member` touches an absent member
/// and nothing else), and only a union contributes a variant segment, so every other read and
/// every other failure passes through as it was raised.
fn within_variant(
    outcome: Result<(), SerdeError>,
    variants: bool,
    member: &Schema,
) -> Result<(), SerdeError> {
    match (outcome, variants, member.member_name()) {
        (Err(failed), true, Some(variant)) => Err(::aws_smithy_schema_server::within_member(
            failed, variant,
        )),
        (outcome, _, _) => outcome,
    }
}

/// The dotted path of `member` inside the position at `at`, spelled the way a clause spells
/// a member. A schema carrying no member name — a collection's own sub-member — adds no
/// segment of its own.
fn member_path(at: &str, member: &Schema) -> String {
    match member.member_name() {
        Some(name) => joined(at, &path::member(name)),
        None => at.to_string(),
    }
}

/// `segment` appended to the path `at`, which is empty at the input shape itself.
fn joined(at: &str, segment: &str) -> String {
    if at.is_empty() {
        segment.to_string()
    } else {
        format!("{at}.{segment}")
    }
}

/// One modelled operation served so a request omitting SEVERAL `@required` members is
/// refused with a clause for each of them, rather than with the one clause the read that
/// stopped at the first absence can carry.
///
/// A service wraps every modelled operation of its own in this and hands the table back
/// from `Service::override_operation`; the wrapper needs the REQUEST, which the refusal
/// wording seam (`Service::override_refusal`) is not given — it is handed the violations
/// alone, so the members behind the first absence cannot be found there. Every service that
/// states every absence needs this same wrapping; this is that wrapper, once.
///
/// Holds no operation and no engine: it carries what the two walks need about the operation
/// as VALUES — its routing key, the read that builds its input, that input's `Schema` and its
/// pass — beside the auth schemes the generated operation reports for itself. A request
/// nothing is hidden behind is delegated to the one operation instance the service's own
/// routing table built, so there is no second instance of any operation and no second store.
///
/// ONE type for every operation rather than one per operation: what is per operation is the
/// four values [`StatingEveryAbsence::new`] reads off it, so a binary linking every service of
/// this workspace carries one `run`, one vtable and one state machine for this wrapper instead
/// of one of each per wrapped operation (the note above
/// [`crate::validation::MAX_VIOLATIONS`] states that rule).
///
/// The cost is the one [`crate::front_door`] documents for its own placement: the collecting
/// walk runs on EVERY request, so a request this wrapper does not refuse is read and walked
/// twice, once here and once in the operation's own sequence, because the framework hands no
/// already-built input to an operation. The second, re-reading walk is paid only by a
/// request that already broke a requirement, and is bounded in passes and in positions by
/// this crate rather than by the caller (see the module header).
///
/// The words are not chosen here either: the violations go back through the service's own
/// refusal rendering (`Service::override_refusal` over
/// `ErasedServiceDefinition::refusal_response`), so a refusal stating three absences and one
/// stating a single value outside its bound are the same envelope, code and clause wording.
///
/// A service whose own answer to what this walk finds BESIDE the absences is a whole response
/// — a union set other than exactly once, which no violation can carry — attaches it as a
/// [`FurtherRefusal`] ([`StatingEveryAbsence::serving_further`]), so the wiring stays here and
/// only the sentence is the service's.
pub struct StatingEveryAbsence {
    /// The routing key the model names the operation by, which is the key its one generated
    /// instance is filed under.
    name: &'static str,
    /// The read that builds that operation's input, as the function pointer this crate
    /// instantiates once per input TYPE ([`crate::validation::read_input`] says why).
    read: crate::validation::ReadInput,
    /// The input shape the request is read into and validated against.
    schema: &'static Schema,
    /// One pass of the re-reading walk over that input ([`one_pass`]).
    pass_of: OnePass,
    /// The auth schemes the GENERATED operation of this key reports, read off the service's
    /// own routing table when this wrapper was built and answered verbatim
    /// ([`ErasedOperation::auth_schemes`]), so standing in front of an operation cannot
    /// change what authentication its requests are held to.
    auth_schemes: Option<&'static [&'static str]>,
    /// What the SERVICE answers for what this walk finds beside the absences, or `None` for
    /// an operation whose refusals are the absences alone — in which case a request that
    /// breaks no rule is not read a second time at all.
    further: Option<FurtherRefusal>,
}

/// A refusal of one request that no [`Violation`] can carry, answered WHOLE by the service
/// that attached it: a union-typed member set other than exactly once is the case this exists
/// for, since a union's arity is no constraint and so appears in no violation list.
///
/// Handed the codec the request is served in — so the answer is serialized in the service's
/// own envelope, exactly as one of its handlers' errors is — and what the request left
/// [`Unstated`]. `None` declines, leaving the request to the layers behind the door.
///
/// A function POINTER, not a boxed closure: what a service answers here is a property of the
/// service rather than of one request, so it carries no state and one table entry costs no
/// allocation.
pub type FurtherRefusal = fn(&dyn ServerHttpProtocol, &Unstated) -> Option<RtResponse>;

/// What this wrapper refuses a request with, when it has something the sequence behind it
/// cannot state.
enum Unserved {
    /// Every `@required` member the request omitted, as violations for the service's own
    /// refusal wording.
    Absences(Vec<Violation>),
    /// The whole response the service's [`FurtherRefusal`] answered.
    Answered(RtResponse),
}

impl StatingEveryAbsence {
    /// The wrapper for `Op`, reading what the walks need off that operation and its auth
    /// schemes off the generated instance `served` holds under its key.
    #[must_use]
    pub fn new<Op: Operation>(served: &dyn ErasedServiceDefinition) -> Self {
        Self::stating::<Op>(served, None)
    }

    /// The wrapper for the operation `reads` names, with `further` answering what this walk
    /// finds beside the absences.
    #[must_use]
    fn stating<Op: Operation>(
        served: &dyn ErasedServiceDefinition,
        further: Option<FurtherRefusal>,
    ) -> Self {
        Self {
            name: Op::NAME,
            read: crate::validation::read_of::<Op>(),
            schema: <Op as Operation>::INPUT_SCHEMA,
            pass_of: one_pass::<Op>,
            auth_schemes: served
                .routing_table()
                .get(Op::NAME)
                .and_then(ErasedOperation::auth_schemes),
            further,
        }
    }

    /// The wrapper for `Op` as the boxed operation a service's own table holds, keyed by
    /// [`Operation::NAME`] — the model-derived key the generated table is keyed by, so a
    /// wrapped operation cannot be filed under a key the protocol never resolves.
    #[must_use]
    pub fn serving<Op: Operation>(
        served: &dyn ErasedServiceDefinition,
    ) -> (&'static str, Box<dyn ErasedOperation>) {
        (Op::NAME, Box::new(Self::new::<Op>(served)))
    }

    /// [`serving`](Self::serving), with the service's own answer to what this walk finds
    /// beside the absences attached ([`FurtherRefusal`]).
    ///
    /// Attached PER OPERATION, so an operation whose input cannot reach what `further`
    /// answers about is registered without it and a request of it that breaks no rule is
    /// never read a second time.
    #[must_use]
    pub fn serving_further<Op: Operation>(
        served: &dyn ErasedServiceDefinition,
        further: FurtherRefusal,
    ) -> (&'static str, Box<dyn ErasedOperation>) {
        (
            Op::NAME,
            Box::new(Self::stating::<Op>(served, Some(further))),
        )
    }
}

/// What this wrapper refuses `req` with, and `None` for every request the framework's own
/// sequence already states in full — including every one the service serves.
///
/// The re-reading walk is asked ONLY where something can be hidden from the collecting walk:
/// exactly ONE absence, which is where a read that stopped at the first missing member hides
/// the rest ([`worth_walking_absences`]), and NO violation at all, where a union's arity is
/// what is left — and that second case is also the request the service SERVES, so it is read
/// again only for an operation whose own answer to that arity is attached
/// ([`FurtherRefusal`]).
///
/// Everything about the operation arrives as VALUES — its read, its input schema and its pass
/// — so this body, and the state machine the `await` below compiles to, exist ONCE for the
/// whole workspace rather than once per wrapped operation.
async fn unserved_read(
    read: crate::validation::ReadInput,
    schema: &'static Schema,
    pass_of: OnePass,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    further: Option<FurtherRefusal>,
) -> Option<Unserved> {
    let violations =
        crate::validation::violations_read(read, schema, protocol, req, Echoes::Submitted)
            .violations;
    let walking =
        worth_walking_absences(&violations) || (violations.is_empty() && further.is_some());
    if !walking {
        return None;
    }
    let unstated = unstated_members_through(protocol, req, pass_of).await;
    let stated = stating_every_absence(violations.clone(), &unstated.omitted);
    // Answered here only where this walk has something ELSE to say than the framework
    // already said: more absences than the read reached, or the one it reached at the
    // position every container it sits inside names. A request the two walks state alike
    // is left to the framework's own sequence, which answers it in the same words.
    if stated != violations {
        return Some(Unserved::Absences(stated));
    }
    further
        .and_then(|further| further(protocol, &unstated))
        .map(Unserved::Answered)
}

impl ErasedOperation for StatingEveryAbsence {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // Everything about the operation was read off it when this wrapper was built, so the
        // sequence below is [`stating_run`] over this one non-generic wrapper: ONE compiled
        // state machine for every operation of every service rather than one per wrapped
        // operation (the note above `crate::validation::MAX_VIOLATIONS` states that rule).
        stating_run(self, svc, req, ctx)
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own, and it must not be able to widen or
        // narrow what the model requires: what is answered here is what the GENERATED
        // operation of this key reports, read off the routing table when this wrapper was
        // built, since this method is handed no service to look it up through.
        self.auth_schemes
    }
}

/// What [`StatingEveryAbsence`] serves one request with: the refusal this walk found, or the
/// generated operation under the wrapper's own routing key answering it.
///
/// One body for the whole workspace, which is why the wrapper arrives as the ONE non-generic
/// type it is rather than as a type parameter's associated items.
fn stating_run<'r>(
    stating: &'r StatingEveryAbsence,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> BoxFuture<'r, RtResponse> {
    let StatingEveryAbsence {
        name,
        read,
        schema,
        pass_of,
        further,
        ..
    } = *stating;
    Box::pin(async move {
        let protocol = svc.definition().wire_protocol(req).protocol();
        match unserved_read(read, schema, pass_of, protocol, req, further).await {
            // Rendered exactly as the framework renders the refusal it would have given
            // for one of these absences: the protocol's own envelope and status, over
            // the code and message this service words its constraint clauses with.
            Some(Unserved::Absences(violations)) => {
                return match svc.override_refusal(&Refusal::Invalid(violations.clone())) {
                    Some(chosen) => {
                        crate::front_door::worded_rejection(svc, req, violations, chosen)
                    }
                    None => {
                        svc.definition()
                            .refusal_response(ProtocolError::Invalid(violations), None, req)
                    }
                };
            }
            // The service answered this one whole, in its own envelope.
            Some(Unserved::Answered(response)) => return response,
            None => {}
        }
        // Nothing hidden here: the request is served by the generated operation, which
        // owns deserialize -> validate -> handle -> serialize and every modelled error,
        // over the same bytes.
        match svc.definition().routing_table().get(name) {
            Some(operation) => operation.run(svc, req, ctx).await,
            // Unreachable in practice: this wrapper is only reachable under the key the
            // generated table registered. Answer the framework's own no-such-operation
            // response rather than inventing one.
            None => svc.definition().routing_error_response(req),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        absence, joined, stating_every_absence, supplied_already, within_variant, worth_walking,
    };
    use aws_smithy_schema::serde::SerdeError;
    use aws_smithy_schema::{Schema, ShapeId, ShapeType};
    use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};

    /// One row of the re-rooting table: the case, the outcome one read returned, whether the
    /// container it returned from was a union, and the position the failure then reports.
    type Rerooted = (&'static str, Result<(), SerdeError>, bool, Option<String>);

    /// A member schema named `Azure`, standing for one variant of a union.
    const VARIANT: Schema = Schema::new_member(
        ShapeId::from_static(
            "smithy.example#Configuration$Azure",
            "smithy.example",
            "Azure",
        ),
        ShapeType::Structure,
        "Azure",
        0,
    );

    /// The member path a failed read reports, or `None` when it reports no path.
    fn reported(outcome: Result<(), SerdeError>) -> Option<String> {
        match outcome {
            Err(SerdeError::MissingMember { member_name }) => Some(member_name),
            _ => None,
        }
    }

    /// RULE: a read that failed inside a union VARIANT reports the variant's own segment in
    /// front of the position it failed at, because a union's own read prepends none; a read
    /// that failed anywhere else, and a failure carrying no position at all, are reported
    /// exactly as they were raised.
    #[test]
    fn a_read_that_failed_inside_a_variant_names_the_variant() {
        let absent = || {
            Err(SerdeError::MissingMember {
                member_name: "tenantIdentifier".to_string(),
            })
        };
        let rows: Vec<Rerooted> = vec![
            (
                "an absence inside a union variant",
                absent(),
                true,
                Some("azure.tenantIdentifier".to_string()),
            ),
            (
                "the same absence inside a structure, which names itself",
                absent(),
                false,
                Some("tenantIdentifier".to_string()),
            ),
            (
                "a failure carrying no position",
                Err(SerdeError::custom("unreadable")),
                true,
                None,
            ),
            ("a read that succeeded", Ok(()), true, None),
        ];
        for (case, outcome, variants, expected) in rows {
            let stated = reported(within_variant(outcome, variants, &VARIANT));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the position {expected:?}, got {stated:?}"
            );
        }
    }

    /// One row of the replacement table: the case, the violations the framework reported,
    /// the members the walk found, and the paths the refusal then states.
    type Replacement = (&'static str, Vec<Violation>, Vec<String>, Vec<String>);

    /// A violation of a value outside a declared constraint, which no walk can add to.
    fn pattern_violation(at: &str) -> Violation {
        Violation {
            path: at.to_string(),
            kind: ViolationKind::Pattern("[a-z]+".to_string()),
            value: Some("A".to_string()),
            sensitive: false,
        }
    }

    /// RULE: the walk is run for exactly two violation sets — none at all, and one absence.
    /// The rows span what the predicate generalises over: the count, and the kind of the
    /// single violation.
    #[test]
    fn only_an_empty_set_and_a_single_absence_are_worth_walking() {
        let rows: Vec<(&str, Vec<Violation>, bool)> = vec![
            ("no violation at all", Vec::new(), true),
            (
                "one absence, where the read stopped",
                vec![absence("name".to_string())],
                true,
            ),
            (
                "one violation that is not an absence",
                vec![pattern_violation("name")],
                false,
            ),
            (
                "two absences, already stated in full",
                vec![
                    absence("name".to_string()),
                    absence("eventBusArn".to_string()),
                ],
                false,
            ),
            (
                "an absence beside a broken constraint",
                vec![absence("name".to_string()), pattern_violation("other")],
                false,
            ),
        ];
        for (case, violations, expected) in rows {
            let walked = worth_walking(&violations);
            assert_eq!(
                walked, expected,
                "case {case:?}: expected worth_walking {expected}, got {walked}"
            );
        }
    }

    /// RULE: a gate whose whole answer is a list of violations walks the request again for
    /// the single absence a stopped read produces and for NOTHING else — a request that
    /// breaks no rule hides nothing behind any absence, so it is handed on unread. The rows
    /// span the count and the kind of the violations reported.
    #[test]
    fn a_request_that_breaks_no_rule_is_not_worth_a_second_read() {
        let rows: Vec<(&str, Vec<Violation>, bool)> = vec![
            (
                "no violation at all, which is the request a service SERVES",
                Vec::new(),
                false,
            ),
            (
                "one absence, where the read stopped",
                vec![absence("name".to_string())],
                true,
            ),
            (
                "one violation that is not an absence",
                vec![pattern_violation("name")],
                false,
            ),
            (
                "two absences, already stated in full",
                vec![
                    absence("name".to_string()),
                    absence("eventBusArn".to_string()),
                ],
                false,
            ),
            (
                "an absence beside a broken constraint",
                vec![absence("name".to_string()), pattern_violation("other")],
                false,
            ),
        ];
        for (case, violations, expected) in rows {
            let walked = super::worth_walking_absences(&violations);
            assert_eq!(
                walked, expected,
                "case {case:?}: expected worth_walking_absences {expected}, got {walked}"
            );
        }
    }

    /// RULE: the violations are replaced by one clause per omitted member wherever the
    /// framework reported a single absence and the walk found members of its own — so the
    /// positions stated are the walk's, which name every container the member sits inside;
    /// every other pairing keeps the framework's own violations exactly as reported.
    #[test]
    fn every_omitted_member_replaces_the_single_absence_and_nothing_else() {
        let one = vec![absence("entries.1.member.source".to_string())];
        let found = [
            "entries.1.member.source".to_string(),
            "entries.2.member.detailType".to_string(),
        ];
        let rows: Vec<Replacement> = vec![
            (
                "one absence, two found",
                one.clone(),
                found.to_vec(),
                found.to_vec(),
            ),
            (
                "one absence the walk agrees is the only one",
                one.clone(),
                vec!["entries.1.member.source".to_string()],
                vec!["entries.1.member.source".to_string()],
            ),
            (
                "one absence the walk places inside a union variant",
                vec![absence("connectorConfiguration.tenantIdentifier".to_string())],
                vec!["connectorConfiguration.azure.tenantIdentifier".to_string()],
                vec!["connectorConfiguration.azure.tenantIdentifier".to_string()],
            ),
            (
                "one absence and a walk that found none",
                one.clone(),
                Vec::new(),
                vec!["entries.1.member.source".to_string()],
            ),
            (
                "a broken constraint, whatever the walk found",
                vec![pattern_violation("name")],
                found.to_vec(),
                vec!["name".to_string()],
            ),
        ];
        for (case, violations, omitted, expected) in rows {
            let stated: Vec<String> = stating_every_absence(violations, &omitted)
                .into_iter()
                .map(|violation| violation.path)
                .collect();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the clauses at {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a path a pass already supplied, and any position INSIDE it, is a position the
    /// placeholder created rather than one the caller omitted. A SIBLING of a supplied
    /// member, or one whose path merely starts with the same characters, is not.
    #[test]
    fn a_position_inside_a_supplied_member_is_not_one_the_caller_omitted() {
        let supplied = ["configuration".to_string(), "entries.1.member".to_string()];
        let rows: [(&str, bool); 6] = [
            ("configuration", true),
            ("configuration.awsService", true),
            ("entries.1.member.source", true),
            ("entries.2.member.source", false),
            ("configurationExtra", false),
            ("name", false),
        ];
        for (at, expected) in rows {
            let inside = supplied_already(at, &supplied);
            assert_eq!(
                inside, expected,
                "case {at:?}: expected supplied_already {expected}, got {inside}"
            );
        }
    }

    /// RULE: a path is the segments joined with `.`, and the input shape itself contributes
    /// no segment — so the spelling is the one a clause states a position with.
    #[test]
    fn a_path_opens_at_the_input_shape_and_joins_its_segments() {
        assert_eq!(joined("", &path::member("Entries")), "entries");
        assert_eq!(joined("entries", &path::element(2)), "entries.2.member");
        assert_eq!(
            joined("entries.2.member", &path::member("DetailType")),
            "entries.2.member.detailType"
        );
        assert_eq!(
            joined("requestItems", &path::entry("MyTable")),
            "requestItems.MyTable.member"
        );
    }
}
