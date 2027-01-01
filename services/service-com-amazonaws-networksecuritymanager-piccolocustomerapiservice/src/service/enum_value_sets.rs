// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists an enumerated type's admissible values in when the
//! boundary refuses a value outside that type.
//!
//! RULE: a refusal of a value outside an enumerated type lists that type's admissible set
//! in the order the front door's own TABLE of those values is walked — the table's
//! buckets in ascending order, each bucket being the low bits of the value's own string
//! hash ([`::service_common::validation_message::in_hashed_enum_order`], this tree's one
//! home for that derivation) — and not in the order the model declares the type's members
//! in.
//!
//! The order is COMPUTED from the values themselves, so it belongs to the enumerated TYPE
//! and is wired in for EVERY enum of this model: every member targeting one enum is
//! listed alike, in any operation, in whatever binding carried the value, at any depth —
//! a set nested inside a clause stated at a collection member included — and a type the
//! model gains needs nothing added here.
//!
//! Only the ORDER is this module's. Everything else about how a refusal is stated — the
//! counted envelope, the clause, the member path, the value the clause quotes and every
//! other constraint class's requirement — is [`super::stated_refusal`]'s and the fleet's
//! shared home's, so this service cannot word a constraint differently from the services
//! that state the same sentence.

use ::service_common::validation_message::{hashed_enum_order, in_hashed_enum_order};
use ::smithy_server_runtime::Violation;

/// `violation` with an enumerated type's admissible values in the order this service lists
/// them; every other violation class comes back untouched.
pub(super) fn in_this_services_order(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

/// `declared`, an enumerated type's admissible values as the model declares them, in the
/// order this service lists them.
///
/// The same order [`in_this_services_order`] puts a reported member's own clause in, over
/// the same shared derivation, so a set nested inside a clause stated at a COLLECTION member
/// reads exactly like one stated at a member the walk reported.
pub(super) fn stated_values(declared: &[String]) -> Vec<String> {
    hashed_enum_order(declared)
        .into_iter()
        .map(str::to_string)
        .collect()
}
