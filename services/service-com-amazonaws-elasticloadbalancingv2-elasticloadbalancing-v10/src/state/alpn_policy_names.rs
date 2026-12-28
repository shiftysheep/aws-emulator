// SPDX-License-Identifier: CC0-1.0

//! The ALPN policy a TLS listener is configured with: how many policies one listener names,
//! and which names the service publishes — stated once for every write that sets the member.
//!
//! `AlpnPolicy` is modelled as a LIST (`smithy_query(query="shape",shape="AlpnPolicyName")`)
//! whose entries the model constrains by nothing, while the member's own documentation states
//! both clauses: "[TLS listeners] The name of the Application-Layer Protocol Negotiation
//! (ALPN) policy. You can specify one policy name. The following are the possible values:
//! `HTTP1Only`, `HTTP2Only`, `HTTP2Optional`, `HTTP2Preferred`, `None`"
//! (`CreateListenerInput$AlpnPolicy`, and the same sentence on
//! `ModifyListenerInput$AlpnPolicy`). So the list is single-valued
//! ([`ALPN_POLICIES_PER_LISTENER`]) and each entry comes out of the published catalogue
//! ([`ALPN_POLICY_NAMES`]), and a request that breaks either clause asks for a listener whose
//! handshake this service could not negotiate:
//!
//! * a list longer than one names no single policy to negotiate under, which is the request's
//!   own shape to fix — this service's `ValidationError`, stating the bound and the count the
//!   request sent ([`alpn_policy_count_message`]);
//! * a name outside the catalogue names no policy at all, which is the modelled
//!   `ALPNPolicyNotSupportedException` — the distinct `ALPNPolicyNotFound` code, stating the
//!   name from the request ([`alpn_policy_not_found_message`]);
//! * a policy on a listener that terminates NO TLS names a negotiation that never happens —
//!   ALPN is negotiated inside the handshake, which such a listener does not perform — and is
//!   this service's `ValidationError` with fixed text
//!   ([`ALPN_POLICY_ON_INSECURE_LISTENER_MESSAGE`], [`check_alpn_policy_listener`]).
//!
//! Both are read off the request alone, so they are judged before anything is looked up or
//! written: a refused create mints no listener, and a refused modify leaves the listener the
//! policy it already holds.
//!
//! What each published name then OFFERS a client during the handshake is
//! [`crate::service::alpn_protocols`], which reads the same catalogue — so a name a write
//! accepts is a name the data plane can negotiate under.

/// How many ALPN policies ONE listener names: `AlpnPolicy` is "the name of the
/// Application-Layer Protocol Negotiation (ALPN) policy. You can specify one policy name."
pub const ALPN_POLICIES_PER_LISTENER: usize = 1;

/// The published `AlpnPolicy` names, from that member's own value list: "The following are
/// the possible values: `HTTP1Only`, `HTTP2Only`, `HTTP2Optional`, `HTTP2Preferred`, `None`"
/// (`CreateListenerInput$AlpnPolicy`).
pub const ALPN_POLICY_HTTP1_ONLY: &str = "HTTP1Only";
/// See [`ALPN_POLICY_HTTP1_ONLY`].
pub const ALPN_POLICY_HTTP2_ONLY: &str = "HTTP2Only";
/// See [`ALPN_POLICY_HTTP1_ONLY`].
pub const ALPN_POLICY_HTTP2_OPTIONAL: &str = "HTTP2Optional";
/// See [`ALPN_POLICY_HTTP1_ONLY`].
pub const ALPN_POLICY_HTTP2_PREFERRED: &str = "HTTP2Preferred";
/// See [`ALPN_POLICY_HTTP1_ONLY`]; this one offers no protocol at all.
pub const ALPN_POLICY_NONE: &str = "None";

/// The WHOLE published catalogue, which is what a requested name is resolved against.
pub const ALPN_POLICY_NAMES: &[&str] = &[
    ALPN_POLICY_HTTP1_ONLY,
    ALPN_POLICY_HTTP2_ONLY,
    ALPN_POLICY_HTTP2_OPTIONAL,
    ALPN_POLICY_HTTP2_PREFERRED,
    ALPN_POLICY_NONE,
];

/// Whether `name` is one of the ALPN policies this service publishes
/// ([`ALPN_POLICY_NAMES`]).
///
/// The names are compared AS THE MEMBER SPELLS THEM — the value list is a set of names, not
/// of spellings — so a differently cased value names no published policy, exactly as the
/// data plane reads them ([`crate::service::alpn_protocols`]).
pub fn publishes_alpn_policy(name: &str) -> bool {
    ALPN_POLICY_NAMES.contains(&name)
}

/// The message a request naming MORE ALPN policies than one listener may hold is refused
/// with: the bound the member states and the count the request sent, which are the two things
/// the caller reads off its own call.
pub fn alpn_policy_count_message(allowed: usize, requested: usize) -> String {
    format!("Up to '{allowed}' ALPN policy can be specified, but '{requested}' were specified")
}

/// The message a request naming an ALPN policy outside the published catalogue is refused
/// with: the name FROM THE REQUEST, which is the one thing the caller has to fix.
pub fn alpn_policy_not_found_message(name: &str) -> String {
    format!("ALPN policy [{name}] is not found")
}

/// The message a request setting an ALPN policy on a listener that terminates NO TLS is
/// refused with. Fixed text: what the caller has to change is the listener's protocol or the
/// member itself, and neither is named by a value the sentence could carry.
pub const ALPN_POLICY_ON_INSECURE_LISTENER_MESSAGE: &str =
    "ALPN policy cannot be set for non secure listeners";

/// Whether a listener on `protocol` carries an ALPN policy at all.
///
/// Application-Layer Protocol Negotiation happens IN the TLS handshake, so only a listener
/// that terminates one has a handshake to negotiate under a policy — the very bracket the
/// member carries ("[TLS listeners] The name of the Application-Layer Protocol Negotiation
/// (ALPN) policy") and the one the refusal words as a SECURE listener
/// ([`ALPN_POLICY_ON_INSECURE_LISTENER_MESSAGE`]). Read through the one reading of that
/// question this crate has ([`super::terminates_tls`]), so the listeners that carry a
/// certificate and a security policy are exactly the ones that carry an ALPN policy.
///
/// `protocol` is the protocol the call LEAVES the listener on, so a request that changes both
/// at once is judged by the listener it would produce. A request naming NO policy asks for no
/// negotiation at all and is judged by none of this, whatever the protocol: the member
/// carrying a policy is what this clause is about.
pub fn check_alpn_policy_listener(
    protocol: Option<&str>,
    policies: &[String],
) -> Result<(), AlpnPolicyRefusal> {
    if !policies.is_empty() && !super::terminates_tls(protocol) {
        return Err(AlpnPolicyRefusal::NotSecure(
            ALPN_POLICY_ON_INSECURE_LISTENER_MESSAGE.to_string(),
        ));
    }
    Ok(())
}

/// Why a requested `AlpnPolicy` cannot be stored — each class under the code Elastic Load
/// Balancing answers it with, which the operation translates into its own error channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlpnPolicyRefusal {
    /// More policies than one listener names: the request's own shape has to be fixed, so it
    /// answers under this service's `ValidationError` with [`alpn_policy_count_message`].
    TooMany(String),
    /// A name the service publishes no policy under, which is the modelled
    /// `ALPNPolicyNotSupportedException` (`ALPNPolicyNotFound`) with
    /// [`alpn_policy_not_found_message`].
    NotFound(String),
    /// A policy on a listener that terminates no TLS, and so negotiates no application
    /// protocol at all: the request's own shape has to be fixed, so it answers under this
    /// service's `ValidationError` with [`ALPN_POLICY_ON_INSECURE_LISTENER_MESSAGE`].
    NotSecure(String),
}

/// Hold a requested `AlpnPolicy` list to both VALUE clauses above, before anything is stored.
///
/// Which LISTENER the policy may be set on is the clause beside this one
/// ([`check_alpn_policy_listener`]), read where the protocol the call leaves the listener on
/// is known.
///
/// The COUNT is judged FIRST — how many policies a listener names does not depend on which
/// names they are, so a list past the bound is refused on the count whatever it carries, and
/// the per-entry walk below is bounded by that number rather than by the length a caller
/// chose to send. A request naming the member at all is held to both clauses, including the
/// EMPTY list, which names no policy and leaves the listener negotiating nothing.
pub fn check_alpn_policy(policies: &[String]) -> Result<(), AlpnPolicyRefusal> {
    if policies.len() > ALPN_POLICIES_PER_LISTENER {
        return Err(AlpnPolicyRefusal::TooMany(alpn_policy_count_message(
            ALPN_POLICIES_PER_LISTENER,
            policies.len(),
        )));
    }
    for policy in policies {
        if !publishes_alpn_policy(policy) {
            return Err(AlpnPolicyRefusal::NotFound(alpn_policy_not_found_message(
                policy,
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every published name is accepted, one at a time, and nothing else is.
    #[test]
    fn one_published_name_is_accepted_and_an_unpublished_one_is_not() {
        for name in ALPN_POLICY_NAMES {
            let accepted = check_alpn_policy(&[name.to_string()]);
            assert_eq!(
                accepted,
                Ok(()),
                "case the published name {name:?}: expected it to be accepted, got {accepted:?}"
            );
        }
        // Names outside the catalogue: a near miss of a published one, a differently cased
        // spelling, a protocol identifier of the wire rather than a policy, and the empty
        // value.
        for name in [
            "HTTP2Required",
            "HTTP3Only",
            "http2only",
            "NONE",
            "h2",
            "",
            " HTTP2Only",
        ] {
            let refusal = check_alpn_policy(&[name.to_string()]);
            assert_eq!(
                refusal,
                Err(AlpnPolicyRefusal::NotFound(format!(
                    "ALPN policy [{name}] is not found"
                ))),
                "case the unpublished name {name:?}: expected the not-found refusal, got \
                 {refusal:?}"
            );
        }
    }

    /// RULE: a list past the one policy a listener names is refused on the COUNT, whatever
    /// names it carries, and the bound itself is accepted.
    #[test]
    fn a_list_past_the_bound_is_refused_on_its_count() {
        // Rows: the empty list, the bound, and lists past it — of published names, of
        // unpublished ones, and of the same name repeated.
        let rows: &[&[&str]] = &[
            &[],
            &["HTTP2Only"],
            &["HTTP1Only", "HTTP2Only"],
            &["HTTP2Only", "HTTP1Only"],
            &["HTTP2Only", "HTTP2Only"],
            &["HTTP2Required", "HTTP2Optional"],
            &["HTTP1Only", "HTTP2Only", "HTTP2Preferred"],
        ];
        for row in rows {
            let policies: Vec<String> = row.iter().map(|name| name.to_string()).collect();
            let answer = check_alpn_policy(&policies);
            let expected = match row.len() > ALPN_POLICIES_PER_LISTENER {
                true => Err(AlpnPolicyRefusal::TooMany(format!(
                    "Up to '{ALPN_POLICIES_PER_LISTENER}' ALPN policy can be specified, but \
                     '{}' were specified",
                    row.len()
                ))),
                false => Ok(()),
            };
            assert_eq!(
                answer, expected,
                "case {row:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: a policy may be set only on a listener that terminates TLS, and the protocol
    /// decides nothing for a request that names no policy.
    ///
    /// The rows are the WHOLE protocol value list of `ProtocolEnum`
    /// (`smithy_query(query="shape",shape="ProtocolEnum")`) plus the listener that names no
    /// protocol at all (a Gateway Load Balancer's), each asked for with a policy and without
    /// one — so a protocol added to the secure set, or dropped from it, fails a row.
    #[test]
    fn a_policy_is_accepted_only_on_a_listener_that_terminates_tls() {
        // (the protocol a listener is left on, whether it negotiates ALPN)
        let protocols: [(Option<&str>, bool); 10] = [
            (Some("HTTPS"), true),
            (Some("TLS"), true),
            (Some("HTTP"), false),
            (Some("TCP"), false),
            (Some("UDP"), false),
            (Some("TCP_UDP"), false),
            (Some("GENEVE"), false),
            (Some("QUIC"), false),
            (Some("TCP_QUIC"), false),
            (None, false),
        ];
        for (protocol, secure) in protocols {
            let named =
                check_alpn_policy_listener(protocol, &[ALPN_POLICY_HTTP2_PREFERRED.to_string()]);
            let expected = match secure {
                true => Ok(()),
                false => Err(AlpnPolicyRefusal::NotSecure(
                    ALPN_POLICY_ON_INSECURE_LISTENER_MESSAGE.to_string(),
                )),
            };
            assert_eq!(
                named, expected,
                "case a policy on {protocol:?}: expected {expected:?}, got {named:?}"
            );
            // A request naming NO policy asks for no negotiation, so the protocol decides
            // nothing about it.
            let unnamed = check_alpn_policy_listener(protocol, &[]);
            assert_eq!(
                unnamed,
                Ok(()),
                "case no policy on {protocol:?}: expected it to be accepted, got {unnamed:?}"
            );
        }
    }
}
