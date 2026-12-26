// SPDX-License-Identifier: CC0-1.0

//! The sentence CloudFront refuses a REQUEST PARAMETER it will not act on with.
//!
//! One wording serves the whole class: a request carries a value in a named member, the
//! service finds that value is not one it can act on for the resource addressed, and it
//! answers the argument error naming THAT member. The member is the only variable part —
//! it is what the caller has to change — and the value that was submitted is never echoed
//! back, so the sentence carries nothing of the request beyond the member's name.
//!
//! This is distinct from the refusals that describe a stored CONFIGURATION: a configuration
//! whose alternate domain names no certificate it names can serve is refused with the
//! alternate-domain-name requirements the configuration broke
//! ([`crate::state::INVALID_VIEWER_CERTIFICATE_MESSAGE`]), which states a property of the
//! document rather than of a parameter. A parameter-level refusal uses the sentence here
//! even when the reason it will not act on the value is a certificate: what the caller
//! submitted was a parameter, and the member is what the answer names.

/// The sentence CloudFront refuses the parameter `member` with, on the wire.
///
/// FIXED text apart from the member's name: it states that the parameter is not one the
/// service will act on, not which value carried it. Recorded behaviour, shared by every
/// path of this service that refuses a parameter under this class — the alternate domain
/// name an association ([`crate::ops::associate_alias`]) or a conflict listing
/// ([`crate::ops::list_conflicting_aliases`]) will not act on, and a configuration member
/// whose tenant parameter reference resolves to nothing
/// ([`unresolvable_parameter_member_message`]).
pub fn invalid_parameter_member_message(member: &str) -> String {
    format!("The parameter {member} contains one or more parameters that are not valid.")
}
