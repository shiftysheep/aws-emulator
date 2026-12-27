// SPDX-License-Identifier: CC0-1.0

//! What the DESYNC MITIGATION MODE of a Classic load balancer does to a request on the
//! listener's own path: whether the load balancer forwards it to a registered instance or
//! answers it itself.
//!
//! `AdditionalAttribute$Key` documents the attribute this reads:
//! "`elb.http.desyncmitigationmode` - Determines how the load balancer handles requests that
//! might pose a security risk to your application. The possible values are `monitor`,
//! `defensive`, and `strictest`. The default is `defensive`."
//!
//! RULE: a request whose HTTP message framing is not written the one way HTTP/1.1 states it —
//! so that two recipients can read two different requests out of the same bytes — is answered
//! by the LOAD BALANCER ITSELF, with no connection to any registered instance, under the modes
//! that refuse that framing, and forwarded unchanged under the modes that tolerate it. The
//! three modes are an ascending scale: `monitor` forwards every request, `defensive` refuses
//! the framings a recipient can read two ways, and `strictest` refuses every framing that is
//! not written as the grammar has it.
//!
//! HOW A REQUEST IS FRAMED is one question for both Elastic Load Balancing surfaces, and the
//! workspace answers it once: the reading, the mode scale, the fields that frame a body and the
//! refusal status are the other model's ([`::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::service::request_framing`],
//! which carries the same switch under `routing.http.desync_mitigation_mode`). What is this
//! surface's own is read here: the attribute the mode is held under, and the one framing the
//! Classic load balancer judges that a listener of the other surface never sees — a body
//! indicator on a request method whose semantics define no payload
//! ([`BODILESS_METHODS`]), where one recipient reads the bytes after the header block as this
//! request's body and the next reads them as the request that follows it. Such a request still
//! states ONE length, so nothing can be hidden inside it: it is
//! [`Framing::NotCompliant`], the class the strictest mode alone refuses.
//!
//! The mode governs the LISTENER's own request path, so it is read only for a listener whose
//! frontend protocol is one the load balancer parses HTTP on ([`HTTP_PROTOCOLS`]): a TCP or
//! SSL listener carries a byte stream whose framing it never interprets.
//!
//! Nothing here is written: deciding how a request is framed reads the stored attribute and
//! the request's own fields, and the refusal is an answer rather than a change of state.

use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::service::request_framing::{
    framing, refuses as mode_refuses, states_a_body, Framing, Mitigation,
    REFUSED_FRAMING_STATUS as SHARED_REFUSED_FRAMING_STATUS,
};

/// The status the load balancer answers a request its mode refuses with: the status either
/// Elastic Load Balancing surface answers a request it will not forward because of the way it
/// is framed.
pub const REFUSED_FRAMING_STATUS: u16 = SHARED_REFUSED_FRAMING_STATUS;

/// The two values of [`crate::state::DESYNC_MITIGATION_MODES`] that are not the documented
/// default, as the attribute's own documentation spells them. The third is what any other
/// value falls to, the default being "`defensive`".
const MONITOR_MODE: &str = "monitor";
const STRICTEST_MODE: &str = "strictest";

/// The frontend protocols whose listeners parse the request this mode is about, from
/// `Listener$Protocol`'s own value list ("HTTP, HTTPS, TCP, or SSL"): the two that carry HTTP
/// requests. A listener of either other protocol carries bytes whose framing the load balancer
/// never reads.
const HTTP_PROTOCOLS: &[&str] = &["HTTP", "HTTPS"];

/// The request methods whose semantics define no payload, so a body indicator on one leaves
/// the bytes after the header block belonging to no message in particular.
///
/// From RFC 9110's method definitions: content on a `GET` or a `HEAD` "has no defined
/// semantics", which is exactly the disagreement an intermediary and an origin can have about
/// where such a request ends.
const BODILESS_METHODS: &[&str] = &["GET", "HEAD"];

/// Whether the load balancer answers this request ITSELF under `mode` instead of forwarding it
/// to a registered instance.
///
/// `listener_protocol` is the frontend protocol of the listener the request reached, `method`
/// its request method, and `headers` one `(name, value)` per header field as it arrived, in
/// order and in any case — a request may carry a framing field more than once, so the whole
/// list is read rather than one lookup per field.
#[must_use]
pub fn refuses(
    mode: &str,
    listener_protocol: &str,
    method: &str,
    headers: &[(&str, &str)],
) -> bool {
    if !HTTP_PROTOCOLS
        .iter()
        .any(|protocol| protocol.eq_ignore_ascii_case(listener_protocol))
    {
        return false;
    }
    mode_refuses(mitigation(mode), request_framing(method, headers))
}

/// Which mitigation the value `mode` names, over the scale both surfaces share.
///
/// The attribute's domain admits `monitor`, `defensive` and `strictest` and nothing else, so
/// any other value — including the absent one — falls to the documented default.
fn mitigation(mode: &str) -> Mitigation {
    match mode.trim() {
        MONITOR_MODE => Mitigation::Monitor,
        STRICTEST_MODE => Mitigation::Strictest,
        _ => Mitigation::Defensive,
    }
}

/// How the framing of a request `method` carrying `headers` reads for a CLASSIC listener: the
/// workspace's reading of the framing headers, and never better than
/// [`Framing::NotCompliant`] for a body indicator on a method that defines no payload (see the
/// module docs).
fn request_framing(method: &str, headers: &[(&str, &str)]) -> Framing {
    let indicated = states_a_body(headers.iter().map(|(name, value)| (*name, *value)));
    let bodiless = BODILESS_METHODS
        .iter()
        .any(|bodiless| bodiless.eq_ignore_ascii_case(method));
    let read = framing(headers.iter().map(|(name, value)| (*name, *value)));
    match (read, bodiless && indicated) {
        (Framing::Compliant, true) => Framing::NotCompliant,
        (read, _) => read,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: what it exercises, the mode in force, the frontend protocol
    /// of the listener the request reached, its method, the header fields it carries, and
    /// whether the load balancer answers it itself.
    type Row = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
        bool,
    );

    /// RULE: each mode refuses the framings its own documentation gives it, a Classic listener
    /// reads a body indicator on a bodiless method as a framing the strictest mode alone
    /// refuses, and a listener that parses no HTTP refuses nothing.
    ///
    /// The rows span what the rule generalises over: each published value of the attribute
    /// (including a value in another case and one the attribute's domain does not admit, both
    /// of which fall to the documented default, since a write of the attribute admits only its
    /// three spellings), each listener protocol the model lists, the framings of each class —
    /// compliant, merely not compliant, and ambiguous — and the methods a body indicator does
    /// and does not belong on.
    #[test]
    fn each_mode_refuses_the_framings_its_documentation_gives_it() {
        let rows: &[Row] = &[
            (
                "a length on a GET under the strictest mode",
                "strictest",
                "HTTP",
                "GET",
                &[("content-length", "5")],
                true,
            ),
            (
                "a zero length on a GET under the strictest mode",
                "strictest",
                "HTTP",
                "GET",
                &[("content-length", "0")],
                true,
            ),
            (
                "a length on a HEAD under the strictest mode",
                "strictest",
                "HTTPS",
                "HEAD",
                &[("content-length", "12")],
                true,
            ),
            (
                "a transfer coding on a GET under the strictest mode",
                "strictest",
                "HTTP",
                "GET",
                &[("transfer-encoding", "chunked")],
                true,
            ),
            (
                "the same request under the monitor mode, which forwards every framing",
                "monitor",
                "HTTP",
                "GET",
                &[("content-length", "5")],
                false,
            ),
            (
                "the same request under the documented default, which tolerates it",
                "defensive",
                "HTTP",
                "GET",
                &[("content-length", "5")],
                false,
            ),
            (
                "the same request under a mode the domain does not admit",
                "monitoring",
                "HTTP",
                "GET",
                &[("content-length", "5")],
                false,
            ),
            (
                "the strictest mode spelled in another case",
                "STRICTEST",
                "HTTP",
                "GET",
                &[("content-length", "5")],
                false,
            ),
            (
                "a TCP listener, whose framing the load balancer never reads",
                "strictest",
                "TCP",
                "GET",
                &[("content-length", "5")],
                false,
            ),
            (
                "an SSL listener, for the same reason",
                "strictest",
                "SSL",
                "GET",
                &[("content-length", "5")],
                false,
            ),
            (
                "a POST that states one length, which is how a payload is framed",
                "strictest",
                "HTTP",
                "POST",
                &[("content-length", "12")],
                false,
            ),
            (
                "a chunked POST, framed by its transfer coding alone",
                "strictest",
                "HTTP",
                "POST",
                &[("transfer-encoding", "chunked")],
                false,
            ),
            (
                "a GET stating no length at all",
                "strictest",
                "HTTP",
                "GET",
                &[("host", "clb")],
                false,
            ),
            (
                "both framing fields on a POST, which a recipient can read two ways",
                "defensive",
                "HTTP",
                "POST",
                &[("content-length", "12"), ("transfer-encoding", "chunked")],
                true,
            ),
            (
                "the same framing under the monitor mode",
                "monitor",
                "HTTP",
                "POST",
                &[("content-length", "12"), ("transfer-encoding", "chunked")],
                false,
            ),
            (
                "two lengths that agree, which the strictest mode alone refuses",
                "strictest",
                "HTTP",
                "POST",
                &[("content-length", "12, 12")],
                true,
            ),
            (
                "the same framing under the documented default",
                "defensive",
                "HTTP",
                "POST",
                &[("content-length", "12, 12")],
                false,
            ),
            (
                "two lengths that disagree, which the default refuses",
                "defensive",
                "HTTP",
                "POST",
                &[("content-length", "12"), ("content-length", "20")],
                true,
            ),
        ];
        for (case, mode, protocol, method, headers, expected) in rows {
            let refused = refuses(mode, protocol, method, headers);
            assert_eq!(
                refused, *expected,
                "case {case:?}: expected refuses to be {expected}, got {refused}"
            );
        }
    }
}
