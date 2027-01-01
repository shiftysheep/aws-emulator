// SPDX-License-Identifier: CC0-1.0

//! Where this service states a constraint one of a LIST member's ELEMENTS broke, and what
//! that clause quotes.
//!
//! # The rule
//!
//! A constraint refusal is the one place the service reports the offending input back, and
//! AWS states one in a fixed template — `N validation error(s) detected: Value '<value>' at
//! '<member path>' failed to satisfy constraint: <requirement>`. For a constraint the
//! ELEMENTS of a list member broke, two halves of that template are not the ones the
//! framework's own constraint walk writes:
//!
//! * the member path is the LIST MEMBER's, with no element position and no `member` step:
//!   the walk reports the offending element (`<list>.<position>.member`), where AWS names
//!   the list the caller sent and nests the ELEMENT shape's whole declared constraint set
//!   inside `Member must satisfy constraint: [ … ]` — the set, not just the one constraint
//!   that happened to fail — so two offending elements of one list, and one element
//!   breaking two constraints, are ONE validation error about one member; and
//! * the value is the LIST the request carried, rendered the way a list renders
//!   (`[<element>, …]`), which is what that member held; no violation carries it, because
//!   the walk found the constraint broken by one element and stores that element alone.
//!
//! Both are the shared crate's renderings
//! ([`::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations_stating_clauses`],
//! which owns the grouping, the nested set read off the operation's own schema, the
//! envelope and every requirement sentence), so nothing about them is this service's own
//! and nothing here can drift from another service's refusal of the same class. What IS
//! this service's own is the error code those clauses travel under
//! ([`crate::scaffolded::VALIDATION_ERROR_CODE`]), the `@pattern` rendering its recordings
//! show (the expression without the anchor pair a whole-value pattern wraps it in,
//! [`::service_common::validation::unanchored`]), the ORDER an enumerated type's value set is
//! listed in ([`super::stated_enum_value_sets`]), the members whose value it withholds
//! ([`super::sensitive_members`]) and the one member whose own clause form it states
//! ([`super::modelled_form_refusals`]).
//!
//! # Where the grouping stops
//!
//! The clause is grouped for a constraint the list's OWN elements broke. A constraint broken
//! by a MEMBER INSIDE a structure element — a managed session policy's `arn`, a provided
//! context's provider ARN, a session tag's key or value — is a clause about THAT member and
//! keeps the path the walk reports it at (the element's position, the `member` step and the
//! member's own name), the one requirement the value broke and the value as submitted, which
//! is what this service's recorded refusals of each show. The shared grouping draws the line
//! in the same place, so neither half is decided here.
//!
//! # Why the request is needed
//!
//! The list a clause quotes is the value the member held, which
//! [`smithy_server_runtime::Service::override_refusal`] is not handed: by the time that
//! seam runs, the walk has kept only the element it refused. The per-operation wrapper in
//! [`super`] reads it from the request ([`::service_common::validation`]'s own collecting
//! walk, which owns every bound on what one clause may quote) and passes it here; a refusal
//! that reaches the seam without a request states the clause with no value at all, exactly
//! as a clause about a collection's own `@length` does.

use aws_smithy_schema::Schema;
use smithy_server_runtime::{Refusal, Refused, Violation};

/// The refusal `violations` earn, worded as the module docs state it: the shared grouping
/// over a list's elements, under the code this service answers a constraint violation with.
///
/// `input_schemas` are the operation input shapes the nested element set is read off — empty
/// where the operation is not known, which states no set and so groups nothing — and
/// `quoted_collection` is asked for the list a grouped clause quotes, by the member path the
/// clause is stated at (`None` stating no value at all). `None` when there is nothing to
/// state.
pub(crate) fn stated(
    violations: &[Violation],
    input_schemas: &[&'static Schema],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    // Whatever a clause quotes — the value one violation is about, or the collection a
    // grouped clause states — is quoted as TEXT: a character with no rendering is stated as
    // the replacement character, the one decision [`super::quoted_value_text`] owns, asked
    // here so both of this service's refusal paths state one value the same way. And where the
    // clause lists an enumerated type's value SET, it is listed in the order this service
    // states that set in ([`super::stated_enum_value_sets`]) — here for the same reason, so
    // neither refusal path can list one type's values differently from the other.
    let quoted: Vec<Violation> = violations
        .iter()
        .map(|violation| {
            ::service_common::validation_message::in_stated_enum_order(
                violation,
                super::stated_enum_value_sets::STATED_ENUM_VALUE_SETS,
            )
        })
        .map(|violation| Violation {
            value: violation.value.map(super::quoted_value_text::renderable),
            ..violation
        })
        .collect();
    let quoted_collection =
        |member: &str| quoted_collection(member).map(super::quoted_value_text::renderable);
    let stated =
        ::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations_stating_clauses(
            &Refusal::Invalid(quoted),
            input_schemas,
            ::service_common::validation::unanchored,
            quoted_collection,
            withholds_value,
            super::modelled_form_refusals::stated_clause,
        )?;
    Some(Refused {
        code: crate::scaffolded::VALIDATION_ERROR_CODE.to_string(),
        message: stated.message,
    })
}

/// Whether the clause `violation` earns states NO value, the two ways this service withholds
/// one ([`super::sensitive_members`], whose module docs state both):
///
/// * a member the model marks `@sensitive` states no value segment at all, whatever the
///   clause was about to carry there; and
/// * a member whose submitted CONTENT this service does not reflect back states none for the
///   bytes it carried — which is a question only a clause that HAS a value to state is asked,
///   so a member the request never carried keeps the `null` the framework writes for it.
///
/// Asked about the violation rather than about its path alone because the second of those two
/// turns on which half the clause is about to state, which no set of member paths expresses.
fn withholds_value(violation: &Violation) -> bool {
    if super::sensitive_members::withholds_value(&violation.path) {
        return true;
    }
    violation.value.is_some()
        && super::sensitive_members::withholds_submitted_content(&violation.path)
}
