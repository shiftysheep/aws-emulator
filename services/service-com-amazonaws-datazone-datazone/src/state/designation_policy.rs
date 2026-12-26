// SPDX-License-Identifier: CC0-1.0

//! The DESIGNATION POLICY layer of a DataZone decision: the refusal a call that layer does
//! not allow is answered with.
//!
//! A DataZone call is decided in two layers. The first is the DOMAIN SCOPE
//! ([`super::ComAmazonawsDatazoneDatazoneState::authorizes_domain`]): may the caller act in
//! this domain at all, which is refused with [`super::not_permitted_message`]. The second is
//! the caller's DESIGNATION POLICY — "A Cedar permit policy that defines what actions
//! designation holders can perform" (smithy_query query="doc"
//! shape="CedarDesignationPolicy") — which settles WHICH of the domain's resources the caller
//! may act on with the permissions it holds, and the service says so: its refusal is the
//! domain-scope sentence plus the clause naming that layer.
//!
//! The two are worded apart because they tell a client different things to do: the first that
//! it is calling in a domain it holds nothing on, the second that a designation has to be
//! widened before the call it made is allowed. Neither is bad input, so neither is reported as
//! a `ValidationException`, and both are decided before anything is written.

use super::not_permitted_message;

/// The `AccessDeniedException` message DataZone answers a call its caller's DESIGNATION
/// POLICY does not allow.
///
/// Recorded behaviour: [`not_permitted_message`] followed by the clause naming the layer that
/// refused. Fixed text apart from the same ONE substitution that sentence takes — the
/// OPERATION NAME, which is `Operation::NAME`, the name the model binds — so nothing about the
/// caller, the domain or what the request addressed appears in it, and the answer is the same
/// on every repeat. Shared by every operation that is refused by this layer, so the wording
/// cannot drift between them.
#[must_use]
pub fn designation_policy_denied_message(operation: &str) -> String {
    format!(
        "{} DesignationPolicy does not allow access.",
        not_permitted_message(operation)
    )
}
