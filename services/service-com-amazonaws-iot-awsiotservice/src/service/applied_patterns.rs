// SPDX-License-Identifier: CC0-1.0

//! The CLASS the validator in front of this service holds a member to, where the expression
//! the model PUBLISHES for that member describes a wider set than that validator admits.
//!
//! ## The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value outside it is refused in the
//! input-validation plane — this service's constraint envelope, naming the member and quoting
//! the expression ([`super::validation`]) — before anything the request names is resolved and
//! before any handler is asked. Where the validator in front of this service measures a member
//! against a class its published expression merely GENERALISES, that rule reaches no request
//! here: the value satisfies the expression as the boundary reads it, travels past the walk
//! and is written into this service's state, so a value AWS refuses as invalid input becomes
//! durable here and the 400 branch of a caller's error handling is never reached.
//!
//! The whole rule — which positions of an operation's input carry an expression, how the class
//! is held to, the bounds one request's evaluation is kept inside, and how the violations are
//! merged with the ones the framework's own walk found — is
//! [`::service_common::unapplied_patterns`], THE HOME for it. Nothing of it is restated here:
//! what this module states is only WHICH class this service's validator applies to WHICH
//! declared expression, and the positions it is applied at are read off the operation's own
//! input SCHEMA, so a further member targeting one of those types — on any operation, in any
//! binding — is held to it without a line being added here.
//!
//! ## Which class, and which members
//!
//! One expression of this model describes a wider set than the validator applies:
//! `^[\p{Graph}\x20]*$`, the POSIX class of VISIBLE characters beside the ASCII space. The
//! engine the framework's boundary compiles a `@pattern` with reads no `\p{Graph}` at all, and
//! treats an expression it cannot compile as SATISFIED (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`), so every value of such a member is
//! admitted there — including the control characters and the non-ASCII spaces the class admits
//! nothing of. Held here as the class itself ([`is_printable_text`]), which is a linear pass
//! over the value and no matching at all.
//!
//! Six string shapes of this model declare that expression
//! (`smithy_query(query="shape",shape="AuditDescription,BillingGroupDescription,CustomMetricDisplayName,FleetMetricDescription,SecurityProfileDescription,ThingGroupDescription")`),
//! and the class follows the SHAPE: the walk over an input schema reaches every member
//! targeting one of them, and the two that a request carries INSIDE a structure are reached by
//! naming that structure ([`NESTED_BODY_SHAPES`]), which a member schema cannot name for
//! itself.
//!
//! ## What is NOT decided here
//!
//! Nothing about the refusal. Each violation is reported as the member's DECLARED expression,
//! so the clause, its value half, the counted envelope and the error shape are
//! [`super::validation`]'s own — the same ones a clause the framework's walk found carries —
//! and a request breaking one of each is ONE counted refusal.

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use ::service_common::unapplied_patterns::{AdmittedValues, NestedBodyShapes};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, ServerHttpProtocol, Service,
    Violation,
};
use ::unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

/// The expression the shapes admitting printable text and the ASCII space declare, as the
/// model writes it.
const PRINTABLE_TEXT: &str = r"^[\p{Graph}\x20]*$";

/// The structures a request BODY carries below an input's own members whose members declare
/// one of the expressions above: the properties of a THING GROUP and of a BILLING GROUP, each
/// carrying that resource's description
/// (`smithy_query(query="shape",shape="ThingGroupProperties,BillingGroupProperties")`).
///
/// A member schema carries its member's name and type rather than its target shape's members,
/// so a position inside such a structure is out of reach of a walk over the input schema alone
/// ([`::service_common::unapplied_patterns`] records that as the one thing a caller has to
/// name). The member names and their constraints are still the model's.
const NESTED_BODY_SHAPES: NestedBodyShapes = &[
    (
        "thingGroupProperties",
        &crate::ops::types::ThingGroupProperties::SCHEMA,
    ),
    (
        "billingGroupProperties",
        &crate::ops::types::BillingGroupProperties::SCHEMA,
    ),
];

/// Which values the class this service's validator applies to the member declaring `declared`
/// admits, or `None` for an expression it applies as published.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its model
/// declares and a member whose expression is not among these is untouched.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        PRINTABLE_TEXT => Some(is_printable_text),
        _ => None,
    }
}

/// Whether `value` is text [`PRINTABLE_TEXT`] admits: every character of it is either the
/// ASCII space the expression names beside the class, or a VISIBLE character.
///
/// A character is visible where it belongs to none of the two Unicode groups a POSIX `graph`
/// class excludes — the SEPARATORS (a space of any kind, a line or paragraph separator) and the
/// OTHERS (a control, format, surrogate, private-use or unassigned code point) — which is the
/// reading `graph` is defined by. The groups come from the maintained
/// [`::unicode_properties`] tables rather than from a character range written here, so a code
/// point this admits is one Unicode assigns to a visible category.
///
/// The emptiness the expression admits (`*`) falls out of the same reading: a value with no
/// characters has none outside the class.
fn is_printable_text(value: &str) -> bool {
    value.chars().all(|character| {
        character == ' '
            || !matches!(
                character.general_category_group(),
                GeneralCategoryGroup::Separator | GeneralCategoryGroup::Other
            )
    })
}

/// How the violations of ONE request against the class are collected: the shared walk bound to
/// one operation's input schema and to the read of its own input type.
///
/// A function pointer rather than a body compiled per operation: the deciding around it is the
/// shared walk's and [`stated`]'s, each ONE body for every operation of every service, because
/// the one integration-test binary of this workspace links every service crate at once and a
/// generic body is one copy per operation of each of them.
type Collect = fn(&dyn ServerHttpProtocol, &WireRequest) -> Vec<(Violation, SubmittedEcho)>;

/// Every value of `req` this service's validator refuses for the class it applies to `Op`'s
/// members — the forwarding this layer compiles per operation, and nothing else.
pub(super) fn violations_outside_the_applied_class<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &WireRequest,
) -> Vec<Violation> {
    collected::<Op>(protocol, req)
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect()
}

/// [`violations_outside_the_applied_class`] with the echo each violation was collected with
/// kept, which is the form the shared walk answers in.
fn collected<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &WireRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    ::service_common::unapplied_patterns::violations_outside_the_applied_class::<Op>(
        protocol,
        req,
        applied_class,
        NESTED_BODY_SHAPES,
    )
}

/// The violations of one refused request stated TOGETHER: the ones the framework's own walk
/// found and the ones `outside` the class this service applies, in the order one refusal states
/// its clauses — and the walk's own alone where the class refused nothing.
///
/// Non-generic for the reason [`Collect`] states: the merge is the same for every operation, so
/// only the operation's input schema reaches it.
pub(super) fn stated_together(
    schema: &'static ::aws_smithy_schema::Schema,
    walked: Vec<Violation>,
    outside: Vec<Violation>,
) -> Vec<Violation> {
    if outside.is_empty() {
        return walked;
    }
    ::service_common::unapplied_patterns::stated_together(schema, walked, outside)
}

/// ONE operation served so that the class this service's validator applies to its members is
/// applied to the request.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared engine,
/// so a request the class admits is answered exactly as it was before.
///
/// The wrapped operation is held ERASED, with the walk over its own input handed over beside it
/// ([`Collect`]), for the reason that type states: one wrapper type serves every operation of
/// this service rather than one per operation. It is placed BEHIND the layer that states the
/// clauses the framework's walk found
/// ([`::service_common::quoted_refusals::QuotedRefusals`], which serves the wrapped operation
/// only for a request that walk admitted), so the clauses of one refusal stay in the order
/// those two layers run in; where this service's OWN refusal layer states the walk's clauses
/// ([`super::modelled_refusal`]), the two sets are merged into one counted refusal instead
/// ([`stated_together`]).
pub(super) struct ApplyingTheDeclaredClass {
    operation: Box<dyn ErasedOperation>,
    collect: Collect,
    /// The error shape the operation's own plane states an invalid request with.
    code: &'static str,
}

impl ApplyingTheDeclaredClass {
    /// Serve `operation` — already wrapped, so no longer an [`Operation`] — with the class
    /// applied to the members of `Op`, the operation it serves.
    pub(super) fn over<Op: Operation>(
        operation: Box<dyn ErasedOperation>,
        code: &'static str,
    ) -> Self {
        Self {
            operation,
            collect: collected::<Op>,
            code,
        }
    }
}

impl ErasedOperation for ApplyingTheDeclaredClass {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r WireRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, WireResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that await
            // would make this future non-`Send`.
            if let Some(refused) = stated(svc, req, (self.collect)(svc.definition().protocol(), req), self.code) {
                return refused;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// How this service states the refusal `found` earns under the error shape `code`, or `None`
/// for a request the class refused nothing of.
///
/// The clause and the envelope are [`super::validation`]'s own, which is what makes a value
/// refused here read exactly like one the framework's walk refused. Non-generic for the reason
/// [`Collect`] states.
fn stated(
    svc: &dyn Service,
    req: &WireRequest,
    found: Vec<(Violation, SubmittedEcho)>,
    code: &str,
) -> Option<WireResponse> {
    if found.is_empty() {
        return None;
    }
    // The violation already carries the value this service's clause would quote — the walk that
    // found it owns every bound on what one clause may quote — so the echo beside it is not
    // read again here.
    let violations: Vec<Violation> = found
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect();
    let stated = super::validation::refused_under(
        &Refusal::Invalid(violations.clone()),
        code,
        &::std::collections::HashSet::new(),
        &[],
        &|_| None,
    )?;
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
        Some(stated),
        req,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expression this module keys its class by is one the MODEL really declares, read off
    /// the model that generated this crate.
    #[test]
    fn the_class_is_keyed_by_an_expression_the_model_declares() {
        let model = ::std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/smithy-model/com-amazonaws-iot-awsiotservice.json"
        ))
        .expect("the model that generated this crate ships beside it");
        assert!(
            model.contains(&PRINTABLE_TEXT.replace('\\', "\\\\")),
            "expected the model to declare {PRINTABLE_TEXT:?}"
        );
        assert!(
            applied_class(PRINTABLE_TEXT).is_some(),
            "expected a class for {PRINTABLE_TEXT:?}"
        );
        assert!(
            applied_class(r"^[^\p{C}]+$").is_none(),
            "expected no class for an expression the boundary compiles and applies as \
             published"
        );
    }

    /// RULE: the class admits visible characters and the ASCII space, and admits nothing of a
    /// value carrying a character of any other kind.
    ///
    /// The rows span what the class decides: the empty text the `*` admits, text of the ASCII
    /// visible range, text carrying the space the expression names, visible characters beyond
    /// ASCII (letters, marks, numbers, punctuation and symbols), and each group the class
    /// excludes — a control character, a format character, a private-use code point, and a
    /// space that is not the ASCII one.
    #[test]
    fn only_visible_characters_and_the_ascii_space_are_admitted() {
        // (case, the submitted text, whether the class admits it)
        let rows: [(&str, &str, bool); 14] = [
            ("the empty text", "", true),
            ("ASCII letters and digits", "re-key7", true),
            ("punctuation and symbols", "re-key: batch #7 (owner=field/ops)!", true),
            ("text carrying the ASCII space", "weak key finding under review", true),
            ("letters beyond ASCII", "clé faible à revoir", true),
            ("a combining mark", "cle\u{301} faible", true),
            ("a number beyond ASCII", "batch \u{661}", true),
            ("a symbol beyond ASCII", "cost \u{20ac}7", true),
            ("a tab", "re-key due\tafter batch 7", false),
            ("a newline", "re-key due\nafter batch 7", false),
            ("another ASCII control character", "re-key\u{7}", false),
            ("a format character", "re-key\u{200b}due", false),
            ("a private-use code point", "re-key\u{e000}due", false),
            ("a no-break space", "re-key\u{a0}due", false),
        ];
        for (case, submitted, admitted) in rows {
            assert_eq!(
                is_printable_text(submitted),
                admitted,
                "case {case:?}: expected the class to admit it = {admitted}, got {:?} for \
                 {submitted:?}",
                is_printable_text(submitted)
            );
        }
    }
}
