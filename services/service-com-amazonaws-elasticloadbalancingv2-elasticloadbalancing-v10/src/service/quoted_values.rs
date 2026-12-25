// SPDX-License-Identifier: CC0-1.0

//! The value half of a constraint clause this service refuses a request with: the value the
//! request carried, rendered in full.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, with
//! one clause per violation — `Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`. The clause is the only place the server reports the offending
//! input back, so the value between the quotes is the one the request SENT, rendered the way
//! that value renders: a string as its own bytes however long they are, and a collection as
//! its elements (`[<element>, …]`, each structure element as
//! `<ShapeName>(<member>=<value>, …)`).
//!
//! The framework's own constraint walk states neither. It renders a long value through a
//! ceiling of its own — a byte-bounded prefix plus `... [<n> bytes]` — and a collection,
//! whose `@length` is checked ON THE MEMBER before the walk descends into the elements, as a
//! size summary (`<n> items`, `<n> entries`,
//! `vendor/smithy-schema-server/src/constraints.rs`). Both are wire text AWS never emits, so
//! a caller that parses the quoted value out of the clause, or compares it with what it sent,
//! is shown a value it never submitted.
//!
//! # Where it is applied
//!
//! The walk that writes those renderings is vendored and read-only, and
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) — the seam
//! a service words its refusals in — is handed the violations ALONE, never the request they
//! were found in, so the value cannot be recovered there. It is recovered at the one layer
//! that still holds the request, the per-operation wrapper every operation of this service is
//! served behind ([`super::constraint_clauses`], which also states WHERE a clause about a
//! list's elements is stated and reads the request once for both).
//!
//! This module is the CHOICE of restoring rules that wrapper applies, and nothing else: both
//! rules are `service_common`'s ([`restored_values_and_collections`], the one step for the two
//! of them), so the status, the `ValidationError` code, the `<RequestId>` envelope, the clause
//! count, the member paths, the requirements and the stated enum value-set order are
//! unchanged, and only the value half of a clause differs — and only where the framework wrote
//! its own rendering in place of the request's value.
//!
//! Two clause classes are restored: the one whose stored text IS the framework's elision of a
//! submitted value, and the one whose stored text is the framework's size summary of a
//! collection the request carried. Every other clause keeps the framework's text — a
//! collection the shared walk cannot render, or one past the bounds that walk states, keeps
//! the summary, which is the fail-safe direction.

use service_common::quoted_refusals::restored_values_and_collections;
use service_common::validation::SubmittedEcho;
use smithy_server_runtime::Violation;

/// `refusing` — every violation of one request paired with how a clause can state the value it
/// is about — with the value half of each clause restored to what the request carried, under
/// the two rules this module's header names.
pub(crate) fn quoting_submitted_values(
    refusing: Vec<(Violation, SubmittedEcho)>,
) -> Vec<Violation> {
    restored_values_and_collections(refusing)
}
