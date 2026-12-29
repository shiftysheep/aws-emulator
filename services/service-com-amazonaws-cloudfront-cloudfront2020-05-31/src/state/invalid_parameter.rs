// SPDX-License-Identifier: CC0-1.0

//! The sentence CloudFront refuses a REQUEST PARAMETER it will not act on with.
//!
//! One wording serves the whole class: a request carries a value in a named member, the
//! service finds that value is not one it can act on for the resource addressed, and it
//! answers the argument error naming THAT member. The member is the only variable part —
//! it is what the caller has to change — and the value that was submitted is never echoed
//! back, so the sentence carries nothing of the request beyond the member's name.
//!
//! This is distinct from the refusals that describe a submitted CONFIGURATION: a
//! configuration DOCUMENT that would leave a distribution carrying an alternate domain name no
//! certificate attached to it validates authorization over is refused with the
//! alternate-domain-name requirements ([`crate::state::INVALID_VIEWER_CERTIFICATE_MESSAGE`]),
//! which state a property of the document the call cannot store rather than of a parameter
//! ([`crate::ops::create_distribution`], [`crate::ops::update_distribution`]). The sentence here
//! is what a call that submits no such document answers a parameter it will not act on with —
//! including the one name an association carries ([`crate::ops::associate_alias`], whose only
//! submitted value is that parameter).

/// The sentence CloudFront refuses the parameter `member` with, on the wire.
///
/// FIXED text apart from the member's name: it states that the parameter is not one the
/// service will act on, not which value carried it. Recorded behaviour, shared by every
/// path of this service that refuses a parameter under this class — the alternate domain
/// name a conflict listing will not search on
/// ([`crate::ops::list_conflicting_aliases`]), the alternate domain name an association's
/// target cannot serve ([`crate::ops::associate_alias`]), and a configuration member
/// whose tenant parameter reference resolves to nothing
/// ([`unresolvable_parameter_member_message`]).
pub fn invalid_parameter_member_message(member: &str) -> String {
    format!("The parameter {member} contains one or more parameters that are not valid.")
}
