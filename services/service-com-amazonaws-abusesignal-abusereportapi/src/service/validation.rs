// SPDX-License-Identifier: CC0-1.0

//! How this service states a request it refused for a MODELLED input constraint, before
//! any handler ran: a value outside a declared `@length` or `@range`, outside a
//! `@pattern`, or a `@required` member the request left out.
//!
//! # The rule
//!
//! Every such refusal is HTTP 400 with this service's OWN modelled `ValidationException`
//! — the error the model binds to every operation (`smithy_query(query="digest")` lists
//! it under `common_errors`) — so the body carries that shape's members: the `@required`
//! `message`, and `fieldList`, "a list of the specific input fields that failed
//! validation", whose `path` is "a JSON Pointer expression to the structure member whose
//! value failed to satisfy the modeled constraints"
//! (`smithy_query(query="shape", shape="ValidationException,ValidationExceptionField")`).
//!
//! The parts of that body:
//!
//! * one CLAUSE per violated member, `Value at '<json pointer>' failed to satisfy
//!   constraint: <requirement>` — the member named by the JSON POINTER the model's own
//!   `path` documentation asks for (`/correlationId`, leading slash), and the requirement
//!   naming the modelled constraint with BOTH declared bounds where the member declares
//!   two. The rejected value is not quoted, so no caller input is echoed back; a
//!   `@length` clause states the LENGTH of that value (`Value with length 257 at
//!   '/correlationId' …`), the one number a caller cannot read off its own request
//!   without re-measuring it and the one that says by how much the value overran;
//! * `message`, the envelope [`ENVELOPE`] over the clauses, which states no violation
//!   count;
//! * `fieldList`, one entry per violated member: the same pointer as `path` and that
//!   member's own clause as `message`, so the two halves of the body cannot word one
//!   violation two ways.
//!
//! One member whose LENGTH was wrong is reported ONCE. This service's members state their
//! `@pattern` with a quantifier repeating the `@length` they declare (`^[a-zA-Z0-9-_]{1,256}$`
//! beside `@length(1..256)`), so a value of the wrong length breaks both constraints as one
//! defect, and the LENGTH clause is the one stated — the pattern clause it implies is dropped
//! ([`stated_violations`]).
//!
//! # Why this cannot live in `Service::override_refusal`
//!
//! The framework's own pre-dispatch renderer gets the status (400) and the wire code
//! (`ValidationException`) right and the BODY wrong: its only seam,
//! `Service::override_refusal`, chooses a code and a sentence and nothing else, so the
//! body it writes is `message` alone and `fieldList` — the machine-readable half a client
//! reads the failing member from — is absent. [`modelled_refusal`] therefore states the
//! refusal itself, from the framework's own deserializer and constraint walk, and
//! serializes it through the model's `ValidationException` schema.
//! `super`'s [`ModelledValidation`](super::ModelledValidation) is what puts it in front of
//! every operation, and `super`'s `override_refusal` words anything the framework still
//! renders from these same helpers, so the two paths cannot disagree.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::{Schema, TraitMap};
use ::aws_smithy_schema_server::constraints::{path, LengthTrait, RangeTrait};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::requirement;
use smithy_server_runtime::{Operation, Refused, ServerHttpProtocol, Violation, ViolationKind};

use crate::ops::types::{
    ValidationException, ValidationExceptionField, SCHEMA_VALIDATION_EXCEPTION,
};

/// The wire error code of `com.amazonaws.abusesignal#ValidationException` — the shape
/// name, which is what an SDK matches a restJson1 error on.
pub(super) const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The HTTP status that shape's `@httpError` declares
/// (`smithy_query(query="shape", shape="ValidationException")`).
pub(super) const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The whole of the envelope this service states over the clauses of one refusal: no
/// violation count, and a full stop rather than a colon.
const ENVELOPE: &str = "validation error detected. ";

/// How several clauses of one refusal are separated inside [`ENVELOPE`].
const CLAUSE_SEPARATOR: &str = "; ";

/// The greatest number of violations one refusal states. The framework's constraint walk
/// stops collecting at this many, so this is the same number it used rather than a
/// literal of this crate's own.
const MAX_VIOLATIONS: usize = ::service_common::validation::MAX_VIOLATIONS;

/// The response this service answers a request it refuses before `O`'s handler runs, or
/// `None` when the request reaches that handler.
///
/// `None` also when the modelled error cannot be serialized: that leaves the framework's
/// own refusal path to answer, worded by `super`'s `override_refusal` from these same
/// helpers, rather than answering a 400 with nothing in it.
pub(super) fn modelled_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtResponse> {
    // The framework's OWN machinery — the protocol's deserializer and
    // `constraints::validate` over the built input — so this cannot find a different
    // violation set from the walk that runs behind it. Each violation comes paired with
    // how a clause can state the value it is about, which is where a `@length` clause
    // reads the length it states from.
    let violations =
        ::service_common::validation::refusing_violations_with_echoes::<O>(protocol, req);
    let refused = refusal_for(&violations, Some(O::INPUT_SCHEMA))?;
    protocol
        .serialize_error(
            &refused,
            &SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_CODE,
            VALIDATION_EXCEPTION_STATUS,
        )
        .ok()
}

/// `violations` as the modelled `ValidationException`, or `None` when there is nothing to
/// state.
///
/// Every refusal states the envelope over its clauses and the `fieldList` naming each
/// member, so the body a client reads and the sentence it shows a user come from one
/// walk.
fn refusal_for(
    violations: &[(Violation, SubmittedEcho)],
    input_schema: Option<&Schema>,
) -> Option<ValidationException> {
    let stated = stated_violations(violations);
    if stated.is_empty() {
        return None;
    }
    let clauses: Vec<String> = stated
        .iter()
        .map(|(violation, echo)| clause_for(violation, echo, input_schema))
        .collect();
    Some(ValidationException {
        message: envelope(&clauses),
        field_list: Some(
            stated
                .iter()
                .zip(&clauses)
                .map(|((violation, _), clause)| ValidationExceptionField {
                    path: pointer(&violation.path),
                    message: clause.clone(),
                })
                .collect(),
        ),
    })
}

/// How this service states a refusal the framework renders itself: the same code and the
/// same envelope, which is all [`Refused`] can carry.
///
/// The input schema is not at hand here (the seam is given the violations alone), so a
/// clause states the bound the violation carries, and a `@length` clause states the
/// length only where the walk's own rendering of the value still holds it
/// (`service_common::validation_message::stated_length`).
pub(super) fn refused_for(violations: &[Violation]) -> Option<Refused> {
    let violations: Vec<(Violation, SubmittedEcho)> = violations
        .iter()
        // The request itself is not at hand on this seam, so there is no submitted value
        // to read: what the framework's walk stored on the violation is all there is.
        .map(|violation| (violation.clone(), SubmittedEcho::Unrendered))
        .collect();
    let stated = stated_violations(&violations);
    if stated.is_empty() {
        return None;
    }
    let clauses: Vec<String> = stated
        .iter()
        .map(|(violation, echo)| clause_for(violation, echo, None))
        .collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: envelope(&clauses),
    })
}

/// The violations one refusal states, in the order the walk found them: at most
/// [`MAX_VIOLATIONS`] of them, and at most one clause per member whose LENGTH was wrong.
///
/// A value of the wrong length is one defect, and this service's members state their
/// `@pattern` with a quantifier repeating the `@length` they declare (`^[a-zA-Z0-9-_]{1,256}$`
/// beside `@length(1..256)`, `^[a-zA-Z0-9]{20,64}$` beside `@length(20..64)`), so such a value
/// breaks the pattern too and a refusal stating both clauses would state that one defect
/// twice. The LENGTH clause is the one kept — it is the one that says by how much the value
/// overran — and the pattern clause at that same member is dropped. Every other member keeps
/// every clause it earned, and a member whose length was admissible states its pattern clause
/// as the only thing wrong with it.
fn stated_violations(
    violations: &[(Violation, SubmittedEcho)],
) -> Vec<&(Violation, SubmittedEcho)> {
    let measured: Vec<&str> = violations
        .iter()
        .filter(|(violation, _)| {
            matches!(
                violation.kind,
                ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            )
        })
        .map(|(violation, _)| violation.path.as_str())
        .collect();
    violations
        .iter()
        .filter(|(violation, _)| {
            !matches!(violation.kind, ViolationKind::Pattern(_))
                || !measured.contains(&violation.path.as_str())
        })
        .take(MAX_VIOLATIONS)
        .collect()
}

/// This service's envelope over the clauses of one refusal.
fn envelope(clauses: &[String]) -> String {
    format!("{ENVELOPE}{}", clauses.join(CLAUSE_SEPARATOR))
}

/// One violation as this service states it: the member named by its JSON pointer and the
/// requirement it failed, with no echo of the value the caller sent.
///
/// A `@length` violation states the LENGTH of that value in front of the member (`Value
/// with length <n> at '<pointer>' …`), which is the number the check counted and the one
/// part of the value the clause carries; every other class names the member and the
/// requirement alone. That number is read by
/// [`service_common::validation_message::stated_length`], which owns the one reading of
/// the walk's own renderings for every service, and is `None` where nothing at hand
/// measures the value — a clause then names the member and the requirement alone. A member
/// the model marks `@sensitive` states no length either: its length is the one thing the
/// clause could still say about a value the model asks not to be reported, and the
/// validating walk marks the violation so that whoever words it can leave it out.
fn clause_for(
    violation: &Violation,
    echo: &SubmittedEcho,
    input_schema: Option<&Schema>,
) -> String {
    let declared = input_schema.and_then(|schema| member_traits(schema, &violation.path));
    let counted = (!violation.sensitive)
        .then(|| ::service_common::validation_message::stated_length(violation, echo))
        .flatten();
    let subject = match counted {
        Some(length) => format!("Value with length {length} "),
        None => "Value ".to_string(),
    };
    format!(
        "{subject}at '{}' failed to satisfy constraint: {}",
        pointer(&violation.path),
        requirement_for(violation, declared)
    )
}

/// The requirement `violation` failed, as this service words it — the half of a clause
/// that says what the member had to satisfy, and the sentence its `fieldList` entry
/// carries.
///
/// A member bounded on BOTH sides states both bounds (`Member must have length between 1
/// and 256, inclusive`), which is what the recorded refusal of a value past a `@length`
/// maximum carries; a violation alone carries only the bound it broke, so the pair is
/// read off `declared`, the violated member's own schema traits — the very trait map the
/// framework's walk checked the value against. A member that declares one bound, and
/// every other constraint class, keeps the framework's own requirement sentence
/// ([`service_common::validation_message::requirement`]), so no class is dropped from the
/// body and no sentence is spelled twice.
fn requirement_for(violation: &Violation, declared: Option<&TraitMap>) -> String {
    let stated = match &violation.kind {
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => declared
            .and_then(length_bounds)
            .map(|(low, high)| format!("Member must have length between {low} and {high}, inclusive")),
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) => declared
            .and_then(range_bounds)
            .map(|(low, high)| format!("Member must be between {low} and {high}, inclusive")),
        _ => None,
    };
    stated.unwrap_or_else(|| requirement(violation.kind.clone()))
}

/// The member path spelled as the JSON POINTER the model's `ValidationExceptionField$path`
/// documentation asks for, which is [`service_common::json_pointer`]'s one translation of
/// the dotted path the framework's constraint walk reports.
fn pointer(dotted: &str) -> String {
    ::service_common::json_pointer::json_pointer(dotted)
}

/// The traits of the top-level member `path` names, or `None` when `path` names none of
/// `input_schema`'s members or reaches INSIDE one.
///
/// Only a top-level member's schema is reachable: a member schema carries its own name and
/// its own constraints, and nothing of the shape it targets, so there is no nested member
/// to look up. A nested violation therefore states the bound it carries.
fn member_traits<'schema>(input_schema: &'schema Schema, dotted: &str) -> Option<&'schema TraitMap> {
    input_schema
        .members()
        .iter()
        .copied()
        .find(|member| {
            member
                .member_name()
                .is_some_and(|name| path::member(name) == dotted)
        })
        .and_then(Schema::traits)
}

/// Both bounds the member's `@length` declares, or `None` unless it declares two.
fn length_bounds(traits: &TraitMap) -> Option<(String, String)> {
    let length = traits
        .get(&LengthTrait::TRAIT_ID)?
        .as_any()
        .downcast_ref::<LengthTrait>()?;
    Some((length.min?.to_string(), length.max?.to_string()))
}

/// Both bounds the member's `@range` declares, or `None` unless it declares two.
fn range_bounds(traits: &TraitMap) -> Option<(String, String)> {
    let range = traits
        .get(&RangeTrait::TRAIT_ID)?
        .as_any()
        .downcast_ref::<RangeTrait>()?;
    Some((bound(range.min?), bound(range.max?)))
}

/// A `@range` bound as a requirement prints it: an integral bound without a trailing `.0`,
/// a fractional one with its decimals — the rendering the framework's own clause uses for
/// the same bound, so the two cannot print one model constant two ways.
fn bound(value: f64) -> String {
    if value.fract() == 0.0 && value.is_finite() {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    //! The wording of a refusal and the members it fills. What reaches the wire, for
    //! which request, is pinned over the router in `tests/all/aws_worded_refusals.rs`.

    use super::*;

    /// A violation of `kind` on `path`, with no value echoed.
    fn violation(dotted: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: dotted.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// One violation with no submitted value to state, as [`refusal_for`] takes them.
    fn unrendered(violation: Violation) -> (Violation, SubmittedEcho) {
        (violation, SubmittedEcho::Unrendered)
    }

    /// Every constraint class states a clause and names its member in `fieldList`, and the
    /// two halves of the body word the violation the same way.
    #[test]
    fn every_constraint_class_names_its_member_and_its_requirement() {
        let classes = [
            ViolationKind::MissingRequiredMember,
            ViolationKind::MinLength(1),
            ViolationKind::MaxLength(256),
            ViolationKind::MinValue("1".to_string()),
            ViolationKind::MaxValue("50".to_string()),
            ViolationKind::Pattern("^[a-zA-Z0-9-_]{1,256}$".to_string()),
            ViolationKind::UniqueItems,
        ];
        for kind in classes {
            let refused = refusal_for(&[unrendered(violation("correlationId", kind.clone()))], None)
                .unwrap_or_else(|| panic!("case {kind:?}: must be refused"));
            let fields = refused.field_list.clone().unwrap_or_default();
            assert_eq!(
                fields.len(),
                1,
                "case {kind:?}: expected one field, got {fields:?}"
            );
            assert_eq!(
                fields[0].path, "/correlationId",
                "case {kind:?}: expected the member's JSON pointer, got {:?}",
                fields[0].path
            );
            assert_eq!(
                refused.message,
                format!("validation error detected. {}", fields[0].message),
                "case {kind:?}: the envelope must state the field's own clause, got {:?}",
                refused.message
            );
        }
    }

    /// A member bounded on both sides states both bounds; one bounded on a single side,
    /// and a member whose schema is not at hand, state the bound the violation carries.
    #[test]
    fn a_requirement_states_both_declared_bounds() {
        let both_length: TraitMap = {
            let mut map = TraitMap::new();
            map.insert(Box::new(LengthTrait::new(Some(20), Some(64))));
            map
        };
        let max_only: TraitMap = {
            let mut map = TraitMap::new();
            map.insert(Box::new(LengthTrait::new(None, Some(64))));
            map
        };
        let both_range: TraitMap = {
            let mut map = TraitMap::new();
            map.insert(Box::new(RangeTrait::new(Some(1.0), Some(50.0))));
            map
        };

        // (case, the violation the walk found, the member's declared traits, the
        // requirement stated)
        let rows: [(&str, ViolationKind, Option<&TraitMap>, &str); 6] = [
            (
                "a string under a two-sided length",
                ViolationKind::MinLength(20),
                Some(&both_length),
                "Member must have length between 20 and 64, inclusive",
            ),
            (
                "the same member over that length: the same window",
                ViolationKind::MaxLength(64),
                Some(&both_length),
                "Member must have length between 20 and 64, inclusive",
            ),
            (
                "a string over a one-sided length",
                ViolationKind::MaxLength(64),
                Some(&max_only),
                "Member must have length less than or equal to 64",
            ),
            (
                "a string whose member the schema does not carry",
                ViolationKind::MinLength(20),
                None,
                "Member must have length greater than or equal to 20",
            ),
            (
                "a number below a two-sided range",
                ViolationKind::MinValue("1".to_string()),
                Some(&both_range),
                "Member must be between 1 and 50, inclusive",
            ),
            (
                "a number above that range: the same window",
                ViolationKind::MaxValue("50".to_string()),
                Some(&both_range),
                "Member must be between 1 and 50, inclusive",
            ),
        ];

        for (case, kind, declared, expected) in rows {
            let actual = requirement_for(&violation("member", kind), declared);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A member is reported ONCE: the pattern violation a length violation at the same
    /// member implies is dropped, while a pattern violation standing on its own is
    /// stated, and a pattern violation at ANOTHER member is untouched.
    #[test]
    fn one_member_states_one_clause() {
        let length = || violation("correlationId", ViolationKind::MaxLength(256));
        let pattern = |member: &str| {
            violation(
                member,
                ViolationKind::Pattern("^[a-zA-Z0-9-_]{1,256}$".to_string()),
            )
        };

        // (case, the violations the walk found, the pointers the refusal names)
        let rows: [(&str, Vec<Violation>, Vec<&str>); 4] = [
            (
                "a length violation and the pattern violation it implies",
                vec![length(), pattern("correlationId")],
                vec!["/correlationId"],
            ),
            (
                "the same two in the other order",
                vec![pattern("correlationId"), length()],
                vec!["/correlationId"],
            ),
            (
                "a pattern violation standing on its own",
                vec![pattern("correlationId")],
                vec!["/correlationId"],
            ),
            (
                "a pattern violation at another member",
                vec![length(), pattern("clientToken")],
                vec!["/correlationId", "/clientToken"],
            ),
        ];

        for (case, found, expected) in rows {
            let echoed: Vec<(Violation, SubmittedEcho)> =
                found.into_iter().map(unrendered).collect();
            let refused = refusal_for(&echoed, None)
                .unwrap_or_else(|| panic!("case {case:?}: must be refused"));
            let paths: Vec<String> = refused
                .field_list
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.path)
                .collect();
            assert_eq!(
                paths, expected,
                "case {case:?}: expected the refusal to name {expected:?}, got {paths:?}"
            );
            // Whichever clause survived at `correlationId`, the length one is the one a
            // refusal carrying both states.
            if case.contains("implies") {
                assert!(
                    refused.field_list.clone().unwrap_or_default()[0]
                        .message
                        .contains("Member must have length"),
                    "case {case:?}: expected the length clause to be the one stated, got \
                     {refused:?}"
                );
            }
        }
    }

    /// A `@length` clause states the LENGTH the check counted, whichever bound it broke;
    /// no other class states a length.
    #[test]
    fn a_length_clause_states_the_length_that_was_counted() {
        // (case, kind, the value the walk holds, the echo, the subject the clause opens
        //  with)
        let rows: [(&str, ViolationKind, Option<&str>, SubmittedEcho, &str); 4] = [
            (
                "a string over its maximum, re-read from the request",
                ViolationKind::MaxLength(256),
                Some("abc... [257 bytes]"),
                SubmittedEcho::Rendered("a".repeat(257)),
                "Value with length 257 ",
            ),
            (
                "a string under its minimum",
                ViolationKind::MinLength(20),
                Some("sim2real7b6bee00e10"),
                SubmittedEcho::Rendered("sim2real7b6bee00e10".to_string()),
                "Value with length 19 ",
            ),
            (
                "a string of multi-byte characters, counted in characters",
                ViolationKind::MinLength(20),
                Some("\u{e9}\u{e9}\u{e9}"),
                SubmittedEcho::Rendered("\u{e9}\u{e9}\u{e9}".to_string()),
                "Value with length 3 ",
            ),
            (
                "a value past the ceiling the collecting walk states",
                ViolationKind::MaxLength(256),
                Some("aaa... [20000 bytes]"),
                SubmittedEcho::Unrendered,
                "Value ",
            ),
        ];

        for (case, kind, stored, echo, subject) in rows {
            let held = Violation {
                value: stored.map(str::to_string),
                ..violation("correlationId", kind)
            };
            let clause = clause_for(&held, &echo, None);
            let expected = format!("{subject}at '/correlationId' failed to satisfy constraint: ");
            assert!(
                clause.starts_with(&expected),
                "case {case:?}: expected a clause opening {expected:?}, got {clause:?}"
            );
        }

        // Every OTHER class states no length, whatever value the walk holds.
        let others = [
            ViolationKind::MissingRequiredMember,
            ViolationKind::MaxValue("50".to_string()),
            ViolationKind::Pattern("^[a-zA-Z0-9]{20,64}$".to_string()),
        ];
        for kind in others {
            let held = Violation {
                value: Some("abcdef".to_string()),
                ..violation("reportId", kind.clone())
            };
            let clause = clause_for(&held, &SubmittedEcho::Rendered("abcdef".to_string()), None);
            assert!(
                clause.starts_with("Value at '/reportId' "),
                "case {kind:?}: only a length clause states a length, got {clause:?}"
            );
        }

        // A member the model marks `@sensitive` states no length either: the length is the
        // one thing a clause could still say about a value the model asks not to be
        // reported.
        for kind in [ViolationKind::MinLength(20), ViolationKind::MaxLength(256)] {
            let held = Violation {
                value: Some("abcdef".to_string()),
                sensitive: true,
                ..violation("report", kind.clone())
            };
            let clause = clause_for(&held, &SubmittedEcho::Rendered("abcdef".to_string()), None);
            assert!(
                clause.starts_with("Value at '/report' "),
                "case {kind:?}: a sensitive member's clause states no length, got {clause:?}"
            );
        }
    }

    /// No clause quotes the value the caller sent, whichever class refused it.
    #[test]
    fn no_clause_echoes_the_submitted_value() {
        let submitted = "sim2real-probe-abuse-corr";
        let classes = [
            ViolationKind::MaxLength(256),
            ViolationKind::MinLength(20),
            ViolationKind::Pattern("^[a-zA-Z0-9]{20,64}$".to_string()),
            ViolationKind::MaxValue("50".to_string()),
        ];
        for kind in classes {
            let held = Violation {
                value: Some(submitted.to_string()),
                ..violation("correlationId", kind.clone())
            };
            let clause = clause_for(&held, &SubmittedEcho::Rendered(submitted.to_string()), None);
            assert!(
                !clause.contains(submitted),
                "case {kind:?}: expected no echo of the submitted value, got {clause:?}"
            );
        }
    }

    /// An empty violation set is not a refusal: a request the walk found nothing wrong
    /// with is served.
    #[test]
    fn no_violation_is_no_refusal() {
        assert!(
            refusal_for(&[], None).is_none(),
            "an empty violation set must not be a refusal"
        );
        assert!(
            refused_for(&[]).is_none(),
            "an empty violation set must not be worded as a refusal"
        );
    }

    /// Several violations are stated in one uncounted envelope, each naming its own
    /// member.
    #[test]
    fn several_violations_are_stated_in_one_uncounted_envelope() {
        let refused = refusal_for(
            &[
                unrendered(violation("correlationId", ViolationKind::MaxLength(256))),
                unrendered(violation("maxResults", ViolationKind::MaxValue("50".to_string()))),
            ],
            None,
        )
        .expect("two violations are a refusal");
        assert!(
            refused.message.starts_with("validation error detected. ")
                && !refused.message.starts_with(char::is_numeric),
            "expected the uncounted envelope, got {:?}",
            refused.message
        );
        let paths: Vec<String> = refused
            .field_list
            .unwrap_or_default()
            .into_iter()
            .map(|field| field.path)
            .collect();
        assert_eq!(
            paths,
            vec!["/correlationId".to_string(), "/maxResults".to_string()],
            "every violated member must be named, got {paths:?}"
        );
    }
}
