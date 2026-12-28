// SPDX-License-Identifier: CC0-1.0

//! WHICH header names an origin request policy's `Headers` list may carry, which is decided by
//! the behaviour that list belongs to.
//!
//! `OriginRequestPolicyHeadersConfig$HeaderBehavior` says what the list is FOR, one reading per
//! value (`smithy_query(query="shape",shape="OriginRequestPolicyHeadersConfig")`):
//!
//! * `whitelist` — "only the HTTP headers that are listed in the `Headers` type are included in
//!   requests that CloudFront sends to the origin", so the list names headers of the VIEWER's
//!   request and any field name is one;
//! * `allExcept` — the same list read the other way round, the headers held back, so any field
//!   name is one there too;
//! * `allViewerAndWhitelistCloudFront` — "all HTTP headers in viewer requests **and the
//!   additional CloudFront headers** that are listed in the `Headers` type are included …  The
//!   additional headers are added by CloudFront": every viewer header already travels under
//!   this behaviour, so what the list adds can only be a header CloudFront itself adds, which is
//!   one of its own `CloudFront-*` headers. A name outside that namespace adds nothing — the
//!   viewer's own headers are already there — so the configuration describes a list CloudFront
//!   could not act on and is refused, naming the header the caller has to fix
//!   ([`invalid_cloudfront_header_message`]).
//!
//! The condition is a property of the submitted CONFIGURATION alone, so it is judged here, once,
//! for every payload that states one — the call that creates a policy and the call that replaces
//! one's configuration alike — before anything is minted or written, so a refused request leaves
//! no policy and no name of its own behind.

/// The `OriginRequestPolicyHeaderBehavior` whose list names the headers CLOUDFRONT adds, rather
/// than headers of the viewer's request: the one value this module's rule is about.
pub const HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT: &str =
    "allViewerAndWhitelistCloudFront";

/// The namespace CloudFront adds its own headers under, which is what the behaviour above calls
/// "the additional CloudFront headers" and what its refusal names (`CloudFront-*`).
pub const CLOUDFRONT_HEADER_PREFIX: &str = "CloudFront-";

/// Whether `name` is one of the headers CloudFront adds of its own: a field name inside the
/// `CloudFront-*` namespace.
///
/// Compared case-insensitively, because an HTTP field name is case-insensitive — a caller that
/// writes the namespace in another case names the same header — and the prefix alone decides it:
/// which headers CloudFront adds grows with the service (the viewer headers, the device
/// detection headers, the geolocation headers), so the namespace is the rule rather than a list
/// of today's members of it.
///
/// Read over the BYTES of the name, since the value is a caller's and may carry any text: the
/// namespace is ASCII, so comparing its bytes answers the question for every name, and the
/// length is checked first so the comparison reads nothing past the value.
#[must_use]
pub fn is_cloudfront_header(name: &str) -> bool {
    let prefix = CLOUDFRONT_HEADER_PREFIX.as_bytes();
    let bytes = name.as_bytes();
    bytes.len() > prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// The first header of `config`'s `Headers` list that its behaviour does not admit, or `None`
/// when the list carries only headers that behaviour admits — which is every list under every
/// other behaviour.
///
/// Read in the order the configuration states the list, so a configuration naming several is
/// told about the first one.
#[must_use]
pub fn non_cloudfront_whitelisted_header(
    config: &crate::ops::types::OriginRequestPolicyConfig,
) -> Option<&str> {
    if config.headers_config.header_behavior != HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT
    {
        return None;
    }
    config
        .headers_config
        .headers
        .as_ref()
        .and_then(|headers| headers.items.as_deref())
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .find(|header| !is_cloudfront_header(header))
}

/// The sentence CloudFront refuses such a list with, on the wire: fixed text naming the
/// parameter the list arrived in and the namespace a header of it has to be in, around the ONE
/// header the configuration named that is not.
///
/// The header is echoed from the REQUEST, because it is what tells a caller which entry of its
/// list was refused — elided past [`MAX_ECHOED_HEADER_NAME`] through the workspace's one
/// character-boundary-safe elision, as every clause of this service that quotes a value is, so
/// one request cannot be amplified into an arbitrarily long answer.
#[must_use]
pub fn invalid_cloudfront_header_message(header: &str) -> String {
    format!(
        "The parameter Headers contains {} that is not a valid CloudFront-* header.",
        service_common::validation::quoted_echo_up_to(header, MAX_ECHOED_HEADER_NAME)
    )
}

/// The most bytes of a header name a refusal echoes, the bound this service elides every echoed
/// value at.
const MAX_ECHOED_HEADER_NAME: usize = 256;

/// The modelled `InvalidArgument` (HTTP 400) for a `CloudFront-*` whitelist naming a header
/// CloudFront does not add — "An argument is invalid."
#[must_use]
pub fn invalid_cloudfront_header(header: &str) -> crate::ops::types::InvalidArgument {
    crate::ops::types::InvalidArgument {
        message: Some(invalid_cloudfront_header_message(header)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{Headers, OriginRequestPolicyHeadersConfig};

    /// A configuration under `behavior` whose `Headers` list carries `headers`.
    fn config(
        behavior: &str,
        headers: Option<&[&str]>,
    ) -> crate::ops::types::OriginRequestPolicyConfig {
        crate::ops::types::OriginRequestPolicyConfig {
            name: "a-policy".to_string(),
            headers_config: OriginRequestPolicyHeadersConfig {
                header_behavior: behavior.to_string(),
                headers: headers.map(|headers| Headers {
                    quantity: i32::try_from(headers.len()).unwrap_or_default(),
                    items: Some(headers.iter().map(|header| (*header).to_string()).collect()),
                }),
            },
            ..Default::default()
        }
    }

    /// The namespace decides it, in either case, and nothing else does: the prefix itself is no
    /// header, and a name that merely contains it is not inside it.
    #[test]
    fn a_cloudfront_header_is_one_inside_the_namespace() {
        // (case, the header name, whether it is one CloudFront adds) — the namespace written in
        // each case, a header of it, the bare prefix, the empty name, a viewer header, a name
        // that carries the namespace somewhere other than at the front, and names written
        // outside ASCII, whose bytes the namespace comparison must read without splitting a
        // character.
        let rows: [(&str, &str, bool); 12] = [
            (
                "a header of the namespace as the service writes it",
                "CloudFront-Viewer-Country",
                true,
            ),
            ("the namespace in lower case", "cloudfront-is-mobile-viewer", true),
            ("the namespace in upper case", "CLOUDFRONT-FORWARDED-PROTO", true),
            ("one character past the prefix", "CloudFront-A", true),
            ("the bare prefix and nothing under it", "CloudFront-", false),
            ("the empty name", "", false),
            ("a viewer header", "X-Viewer-Probe", false),
            ("a header of the caller's own", "x-sim-tenant", false),
            (
                "a name carrying the namespace other than at the front",
                "X-CloudFront-Viewer-Country",
                false,
            ),
            (
                "a name written outside ASCII, shorter in characters than the namespace",
                "ÀÀÀÀÀÀ",
                false,
            ),
            (
                "a name whose characters straddle the end of the namespace",
                "ABCDEFGHIJÀ-Viewer-Country",
                false,
            ),
            (
                "the namespace followed by a character outside ASCII",
                "CloudFront-É",
                true,
            ),
        ];
        for (case, header, expected) in rows {
            assert!(
                is_cloudfront_header(header) == expected,
                "case {case:?}: expected is_cloudfront_header({header:?}) to be {expected}, got \
                 {}",
                is_cloudfront_header(header)
            );
        }
    }

    /// One row of the behaviour table: the case, the behaviour the configuration states, the
    /// `Headers` list it carries (`None` for a configuration stating no wrapper at all) and the
    /// header the rule reports.
    type Row = (&'static str, &'static str, Option<&'static [&'static str]>, Option<&'static str>);

    /// Which configurations the rule refuses: only the behaviour whose list names the headers
    /// CloudFront adds, and only for a name outside that namespace — reported as the first such
    /// name in the order the list states them.
    #[test]
    fn only_the_cloudfront_whitelist_is_held_to_the_namespace() {
        let rows: [Row; 9] = [
            (
                "a CloudFront whitelist naming only headers CloudFront adds",
                HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT,
                Some(&["CloudFront-Viewer-Country", "cloudfront-viewer-address"]),
                None,
            ),
            (
                "a CloudFront whitelist naming a viewer header",
                HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT,
                Some(&["X-Viewer-Probe"]),
                Some("X-Viewer-Probe"),
            ),
            (
                "a CloudFront whitelist whose second entry is outside the namespace",
                HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT,
                Some(&["CloudFront-Viewer-Country", "x-sim-tenant", "x-other"]),
                Some("x-sim-tenant"),
            ),
            (
                "a CloudFront whitelist carrying no list at all",
                HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT,
                None,
                None,
            ),
            (
                "a CloudFront whitelist carrying an empty list",
                HEADER_BEHAVIOR_ALL_VIEWER_AND_WHITELIST_CLOUDFRONT,
                Some(&[]),
                None,
            ),
            (
                "a whitelist of the viewer's own headers",
                "whitelist",
                Some(&["x-sim-tenant"]),
                None,
            ),
            (
                "every viewer header except the ones listed",
                "allExcept",
                Some(&["x-sim-tenant"]),
                None,
            ),
            ("no header at all", "none", None, None),
            ("every viewer header", "allViewer", None, None),
        ];
        for (case, behavior, headers, expected) in rows {
            let config = config(behavior, headers);
            let actual = non_cloudfront_whitelisted_header(&config);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The sentence names the parameter, the namespace and the one header refused, and echoes
    /// nothing longer than this service echoes a value.
    #[test]
    fn the_sentence_names_the_header_it_refused() {
        let message = invalid_cloudfront_header_message("x-sim-tenant");
        assert_eq!(
            message,
            "The parameter Headers contains x-sim-tenant that is not a valid CloudFront-* \
             header.",
            "case \"a header of the caller's own\": got {message:?}"
        );

        let long = "x".repeat(MAX_ECHOED_HEADER_NAME * 2);
        let elided = invalid_cloudfront_header_message(&long);
        assert!(
            elided.len() < long.len(),
            "case \"a header name longer than any field name\": the echo must be elided, got {} \
             bytes",
            elided.len()
        );
        assert!(
            elided.contains(&format!("[{} bytes]", long.len())),
            "case \"a header name longer than any field name\": the elision states the length \
             that was sent, got {elided:?}"
        );
    }
}
