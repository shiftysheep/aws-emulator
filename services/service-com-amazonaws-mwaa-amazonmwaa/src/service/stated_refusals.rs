// SPDX-License-Identifier: CC0-1.0

//! How a request this service REFUSES before any handler ran is worded: the clause each
//! violation states, and the envelope over them.
//!
//! The framework already states every violation class in the AWS sentence
//! (`Value '<v>' at '<path>' failed to satisfy constraint: <requirement>`), and the envelope
//! that counts them, so both are reused rather than re-spelled. What this service states of
//! its own is held here, in the ONE place both of its refusal paths reach — the per-operation
//! layer that has the request ([`super::submitted_collections`]) and the centralized walk's
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) seam — so a
//! clause cannot read two ways depending on which path answered it.

use super::*;

/// One constraint violation, worded the way this service words it.
///
/// The framework already states every violation class in the AWS sentence
/// (`Value '<v>' at '<path>' failed to satisfy constraint: <requirement>`), so that
/// rendering is reused rather than re-spelled — and exactly three things are changed:
///
/// * a `@pattern` requirement quotes the expression the WHOLE value must match
///   ([`advertised_pattern`]). AWS advertises the expression a value must satisfy as a
///   full-match expression, not the find the model declares, and a client that reconstructs
///   the advertised pattern from the message must get one the service really emits;
/// * an ENUM requirement lists the admissible values in the order the front door's own
///   TABLE of them is walked rather than in the order the model declares them
///   ([`stated_enum_values`]);
/// * a clause about a COLLECTION member quotes the collection the request carried rather
///   than the SIZE the framework counted for it. A collection's own `@length` is checked on
///   the collection member, before the walk descends into its elements, and the only
///   rendering that walk has for the value there is `<n> items` / `<n> entries` — text no
///   AWS service emits, where AWS quotes the value the member held, rendered the way a list
///   or a map renders. The collection a NON-EMPTY summary counts has to be read back out of
///   the request, which only the per-operation layer can do ([`submitted_collections`]); the
///   one
///   this layer can state on its own is the EMPTY collection, which its own summary
///   determines completely (`[]`, `{}`), so that one is restored here — in the one place
///   both refusal paths reach, so a clause cannot read two ways.
///
/// The pattern is replaced at its LAST occurrence, which is the requirement clause: the
/// echoed value precedes it, so a caller who sends the pattern text as the value cannot
/// have its own value rewritten.
pub(super) fn constraint_clause(violation: &Violation) -> String {
    let violation = stated_enum_values(violation);
    let violation =
        ::service_common::validation_message::quoting_an_empty_submitted_collection(violation);
    let rendered = violation.message();
    match &violation.kind {
        ViolationKind::Pattern(pattern) => match rendered.rsplit_once(pattern.as_str()) {
            Some((head, tail)) => format!("{head}{}{tail}", advertised_pattern(pattern)),
            None => rendered,
        },
        _ => rendered,
    }
}

/// `violation` with an enumerated type's admissible values listed in the order this service
/// lists them, and any other violation returned unchanged.
///
/// The value set a refusal states is NOT the model's declaration order: the layer in front of
/// this service holds the admissible values in a hash table keyed on each value's own text
/// and enumerates that table, so the set is listed in ascending bucket of the value's string
/// hash. The tree's shared owner of that walk is called rather than re-derived, so the one
/// order cannot be computed two ways; it is read off the values the model declares, so it
/// belongs to the enumerated TYPE and every enum of this model is listed alike with no table
/// of members anywhere.
pub(super) fn stated_enum_values(violation: &Violation) -> Violation {
    ::service_common::validation_message::in_hashed_enum_order(violation)
}

/// A `@pattern` expression as this service advertises it: the expression the WHOLE value has
/// to match.
///
/// A Smithy `@pattern` is a FIND, and a model expresses "the whole value" by anchoring the
/// expression with `^` / `$`. AWS quotes neither form: it quotes the equivalent FULL-MATCH
/// expression, so an anchored expression is quoted without the anchors that made the find
/// total, and one the model leaves open at an end is quoted with a run of any characters
/// spelled at that end — the two readings of the same rule. The tree's shared owner of that
/// rendering is called rather than re-implemented, so one expression cannot be advertised
/// two ways; the CHECK always runs the model's expression as written.
pub(crate) fn advertised_pattern(pattern: &str) -> String {
    ::service_common::validation::whole_value_expression(pattern)
}

/// The dotted path the validating walk names the tagging surface's ARN member with: the
/// lowerCamel spelling of `ResourceArn`, the member `TagResource`, `UntagResource` and
/// `ListTagsForResource` each bind to the `/tags/{ResourceArn}` URI label and the only
/// member of that name in this service's model.
pub(super) const RESOURCE_ARN_PATH: &str = "resourceArn";

/// How the `/tags/{ResourceArn}` operations refuse a value their ARN member cannot be,
/// or `None` when this refusal is not that one.
///
/// A tagging request addresses its resource by an ARN, which that surface PARSES before
/// anything resolves it: a value whose SYNTAX is not that of one of this service's
/// resource ARNs is refused as a malformed resource ARN, with the wire error code that
/// surface publishes ([`crate::scaffolded::BAD_REQUEST_EXCEPTION`]) and its own one-line
/// reason ([`crate::state::INVALID_RESOURCE_ARN_MESSAGE`]) — never with the member path,
/// the submitted value or the model's expression, none of which that refusal states.
///
/// Keyed on the MEMBER, so all three operations that carry it are worded alike, and on the
/// `@pattern` violation alone, which is the parse this surface performs: a value that
/// satisfies the ARN grammar but breaks another of the member's bounds is a different
/// class of refusal and keeps the framework's wording, as does an absent member.
pub(super) fn resource_arn_refusal(violations: &[Violation]) -> Option<Refused> {
    violations.iter().find(|violation| {
        violation.path == RESOURCE_ARN_PATH && matches!(violation.kind, ViolationKind::Pattern(_))
    })?;
    Some(Refused {
        code: crate::scaffolded::BAD_REQUEST_EXCEPTION.to_string(),
        message: crate::state::INVALID_RESOURCE_ARN_MESSAGE.to_string(),
    })
}

/// How this service words every violation `violations` holds, or `None` when it holds none.
///
/// The wording the centralized walk's [`Service::override_refusal`] seam reaches, where a
/// refusal the per-operation layer restated nothing about is worded. A tagging request whose
/// ARN member cannot be an ARN is that surface's own refusal ([`resource_arn_refusal`]);
/// everything else is the counted constraint envelope under the modeled `ValidationException`
/// code.
pub(super) fn stated(violations: &[Violation]) -> Option<Refused> {
    resource_arn_refusal(violations).or_else(|| {
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: constraint_envelope(violations)?,
        })
    })
}

/// The SAME wording for the layer that restated some of those clauses from the request
/// ([`super::submitted_collections`]): the clauses it built — each already this service's own
/// sentence, because that layer words them with [`constraint_clause`] — in the framework's
/// envelope, under the same code, with the tagging surface's own refusal still winning over
/// them.
///
/// It states the same two decisions [`stated`] makes, over the CLAUSES that layer holds rather
/// than over the violations alone: the one clause no violation can carry is the one about a
/// map's KEYS, which that layer states for a member the walk reported nothing about.
pub(super) fn stated_over(violations: &[Violation], clauses: &[String]) -> Option<Refused> {
    resource_arn_refusal(violations).or_else(|| {
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: ::service_common::validation_message::envelope_over(clauses)?,
        })
    })
}

/// The `ValidationException` message for a refusal: the AWS envelope
/// (`N validation error(s) detected: `) over one clause per violation, in the order the
/// framework accumulated them.
///
/// The envelope itself is the tree's shared one
/// ([`::service_common::validation_message::envelope_over`], which reads the count word and the
/// separator back out of the framework's own rendering), so this path and the one the
/// per-operation layer takes ([`stated_over`]) cannot put one clause in two envelopes.
pub(super) fn constraint_envelope(violations: &[Violation]) -> Option<String> {
    let clauses: Vec<String> = violations.iter().map(constraint_clause).collect();
    ::service_common::validation_message::envelope_over(&clauses)
}
