// SPDX-License-Identifier: CC0-1.0

//! How this service NAMES an identity source in a refusal, and the separator the member's
//! list spells one expression with.
//!
//! A module of its own under [`crate::state`], because an `IdentitySource` is held to more
//! than one grammar — the single request parameter a JWT authorizer extracts a token from
//! ([`super::jwt_identity_source`]) and the request data a Lambda authorizer of an HTTP api
//! reads ([`super::request_identity_source`]) — and both refusals are the SAME sentence about
//! the same member, differing only in which forms they go on to name. Holding the sentence
//! here is what keeps the two from wording one refusal two ways.
//!
//! The list is read as the one expression it spells: "the value is a comma-separated string
//! of one or more mapping expressions" (`smithy_query(query="doc",
//! shape="IdentitySourceList")`), so a refusal states the expression the whole list spells,
//! the entries joined by that separator.

/// What separates the mapping expressions one identity-source value spells (see the module
/// header).
pub const IDENTITY_SOURCE_SEPARATOR: &str = ",";

/// The sentence a request whose `IdentitySource` names something the authorizer cannot read
/// an identity from is refused with: the expression the list spells, then what a source of
/// this kind of authorizer has to be.
///
/// `requirement` is the clause the grammar that refused the value states of itself, so the
/// sentence names the forms the caller may choose from and nothing else of the request.
pub fn invalid_identity_source_message(identity_source: &[String], requirement: &str) -> String {
    format!(
        "Invalid identity source expression: {}. The source must be {requirement}",
        identity_source.join(IDENTITY_SOURCE_SEPARATOR)
    )
}

/// Whether `source` names one thing under `prefixes`: a selection expression of one of those
/// forms, carrying a NAME after its prefix.
///
/// Trimmed first, because a value surrounded by whitespace names the same request parameter —
/// which is how the data plane reads an identity source too — and a form carrying nothing
/// after its prefix names nothing at all. The prefix is compared case-insensitively, the same
/// reading the authorization step gives one
/// (`crate::service::data_plane::parameter_name`), so the control plane admits exactly the
/// spellings that step can evaluate.
pub fn names_one_of(source: &str, prefixes: &[&str]) -> bool {
    let source = source.trim();
    prefixes.iter().any(|prefix| {
        source
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && source.len() > prefix.len()
    })
}
