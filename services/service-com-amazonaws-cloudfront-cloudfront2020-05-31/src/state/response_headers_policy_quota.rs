// SPDX-License-Identifier: CC0-1.0

//! The published per-policy QUOTAS and LENGTHS of the response headers a policy states.
//!
//! `ResponseHeadersPolicyConfig$CustomHeadersConfig` is "a list of HTTP response header names
//! and their values" that "CloudFront includes … in HTTP responses that it sends for requests
//! that match a cache behavior that's associated with this response headers policy", and
//! CloudFront publishes a maximum for how many such headers ONE policy may carry, for how long each
//! one's name and value may be, and for how many headers one policy may take OFF a response
//! (`RemoveHeadersConfig`). Each is a property of the CONFIGURATION, so the bounds are judged here,
//! once, for every payload that states one — the call that creates a policy and the call that
//! replaces one's configuration alike — and a configuration past any of them is refused with the
//! error the model binds for exactly that condition, before anything is minted or written, so a
//! refused request leaves no policy and no name of its own behind.

/// The most response headers of its own one response headers policy may add, over which a
/// configuration is refused with the modelled `TooManyCustomHeadersInResponseHeadersPolicy`.
///
/// `ResponseHeadersPolicyCustomHeadersConfig` carries no `@length` in the model, so the bound is
/// not refused before a handler runs. CloudFront's published quota for "Custom headers per
/// response headers policy" is 10, and the error itself points at that quota page ("For more
/// information, see Quotas … in the Amazon CloudFront Developer Guide"), so the bound is that
/// number rather than one chosen here.
pub const MAX_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY: usize = 10;

/// Whether `config` adds more response headers of its own than
/// [`MAX_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY`].
///
/// Counted over the headers the configuration actually LISTS, not over the `Quantity` it states:
/// the two are held to agree by the wrapper rule
/// ([`super::response_headers_policy_quantity_mismatch`]), and what the policy would add is its
/// items. A configuration that states no custom headers section, or one whose section lists
/// none, adds nothing and so is inside the bound.
pub fn response_headers_policy_custom_headers_over_quota(
    config: &crate::ops::types::ResponseHeadersPolicyConfig,
) -> bool {
    config
        .custom_headers_config
        .as_ref()
        .and_then(|section| section.items.as_ref())
        .is_some_and(|items| items.len() > MAX_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY)
}

/// The modelled `TooManyCustomHeadersInResponseHeadersPolicy` (HTTP 400) for a configuration
/// adding more response headers of its own than the published quota
/// ([`MAX_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY`]).
///
/// The sentence states the CONDITION — the request carries more headers than are allowed — so
/// nothing from the request belongs in it, neither the headers nor how many there were, and
/// every refusal of this condition reads the same.
pub fn too_many_custom_headers_in_response_headers_policy(
) -> crate::ops::types::TooManyCustomHeadersInResponseHeadersPolicy {
    crate::ops::types::TooManyCustomHeadersInResponseHeadersPolicy {
        message: Some(TOO_MANY_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY_MESSAGE.to_string()),
    }
}

/// `TooManyCustomHeadersInResponseHeadersPolicy`'s message, on the wire.
///
/// The WIRE text — what the recorded service answers this code with, and what this emulator
/// therefore serves. It differs from the sentence the MODEL's documentation of the shape uses
/// for the same condition ("The number of custom headers in the response headers policy exceeds
/// the maximum. For more information, see Quotas …"): that one documents the condition and
/// points at the quota page, this one is served. Do not "correct" this constant to the
/// documentation sentence.
pub const TOO_MANY_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY_MESSAGE: &str =
    "Your request contains more headers in the Response Headers Policy than are allowed.";

/// The longest ONE response header NAME a policy may add of its own.
///
/// `ResponseHeadersPolicyCustomHeader$Header` is "the HTTP response header name", a plain `string`
/// the model constrains no further (`smithy_query(query="shape",\
/// shape="ResponseHeadersPolicyCustomHeader")` — no `@length`, no `@pattern`), so a longer one is
/// not refused before a handler runs. CloudFront publishes a maximum of 256 characters for a custom
/// header name in a response headers policy ("Quotas", the response-headers-policy quotas), which
/// is where this number comes from.
pub const MAX_CUSTOM_HEADER_NAME_IN_RESPONSE_HEADERS_POLICY: usize = 256;

/// The longest ONE response header VALUE a policy may add of its own, as CloudFront publishes it on
/// the same quota page [`MAX_CUSTOM_HEADER_NAME_IN_RESPONSE_HEADERS_POLICY`] comes from: 1,783
/// characters for a custom header value in a response headers policy.
/// `ResponseHeadersPolicyCustomHeader$Value` carries no `@length` in the model either, so the bound
/// is judged here beside the name's.
pub const MAX_CUSTOM_HEADER_VALUE_IN_RESPONSE_HEADERS_POLICY: usize = 1783;

/// The most headers ONE response headers policy may take OFF a response.
///
/// `ResponseHeadersPolicyConfig$RemoveHeadersConfig` is "a list of HTTP header names that
/// CloudFront removes", `ResponseHeadersPolicyRemoveHeadersConfig` carries no `@length` in the
/// model, and CloudFront publishes the same maximum of 10 for this list that it publishes for the
/// headers a policy ADDS ([`MAX_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY`]), on the same quota page
/// the error the model binds for exactly this condition points at. Over it, the refusal is
/// `TooManyRemoveHeadersInResponseHeadersPolicy`.
pub const MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY: usize = 10;

/// The name the WIRE reports `ResponseHeadersPolicyConfig$CustomHeadersConfig`'s list under, which
/// is the name CloudFront's refusal of one of that list's entries carries — the companion of
/// [`super::REMOVE_HEADERS_PARAMETER`] for the list a policy ADDS.
pub const CUSTOM_HEADERS_PARAMETER: &str = "CustomHeaders";

/// The response header `config` adds whose name or value is longer than the published maximum for
/// it, reported by the header's NAME as the request spelled it, or `None` when every header it adds
/// is inside both bounds.
///
/// Both ends of one header are weighed here, because both are bounded by the same published quota
/// page and both are refused the same way: what the refusal names is the HEADER the configuration
/// could not carry ([`custom_header_too_big_message`]), so which of its two members passed its bound
/// is no part of what the caller is told. The FIRST such header in the list the configuration states
/// is the one reported, so one request is refused the same way however many of them it carries.
/// Counted in CHARACTERS, as a published maximum on a name or a value is.
pub fn response_headers_policy_oversize_custom_header(
    config: &crate::ops::types::ResponseHeadersPolicyConfig,
) -> Option<String> {
    config
        .custom_headers_config
        .as_ref()
        .and_then(|section| section.items.as_ref())
        .and_then(|items| {
            items
                .iter()
                .find(|entry| {
                    entry.header.chars().count() > MAX_CUSTOM_HEADER_NAME_IN_RESPONSE_HEADERS_POLICY
                        || entry.value.chars().count()
                            > MAX_CUSTOM_HEADER_VALUE_IN_RESPONSE_HEADERS_POLICY
                })
                .map(|entry| entry.header.clone())
        })
}

/// The modelled `InvalidArgument` (HTTP 400) for a configuration adding a response header past one
/// of the published lengths ([`response_headers_policy_oversize_custom_header`]).
pub fn custom_header_too_big(header: &str) -> crate::ops::types::InvalidArgument {
    crate::ops::types::InvalidArgument {
        message: Some(custom_header_too_big_message(header)),
    }
}

/// The sentence CloudFront refuses such a configuration with: fixed text naming the PARAMETER the
/// list arrived in ([`CUSTOM_HEADERS_PARAMETER`]) around the header the request named, and nothing
/// else of the request — neither the length it reached nor the bound it passed.
///
/// The same wording the sibling list of this configuration is refused in
/// ([`super::remove_header_not_allowed_message`]), continued for the fault this one states: a
/// parameter contains a header that is too big rather than one that is not allowed. Recorded
/// behaviour for a header NAMED past its maximum.
pub fn custom_header_too_big_message(header: &str) -> String {
    format!("The parameter {CUSTOM_HEADERS_PARAMETER} contains {header} that is too big.")
}

/// Whether `config` takes more headers OFF a response than
/// [`MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY`].
///
/// Counted over the headers the configuration actually LISTS, for the reason
/// [`response_headers_policy_custom_headers_over_quota`] counts its own list's items.
pub fn response_headers_policy_remove_headers_over_quota(
    config: &crate::ops::types::ResponseHeadersPolicyConfig,
) -> bool {
    config
        .remove_headers_config
        .as_ref()
        .and_then(|section| section.items.as_ref())
        .is_some_and(|items| items.len() > MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY)
}

/// The modelled `TooManyRemoveHeadersInResponseHeadersPolicy` (HTTP 400) for a configuration taking
/// more headers off a response than the published quota
/// ([`MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY`]).
///
/// The sentence states the CONDITION, as its sibling quota's does
/// ([`TOO_MANY_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY_MESSAGE`]): nothing from the request
/// belongs in it, so every refusal of this condition reads the same.
pub fn too_many_remove_headers_in_response_headers_policy(
) -> crate::ops::types::TooManyRemoveHeadersInResponseHeadersPolicy {
    crate::ops::types::TooManyRemoveHeadersInResponseHeadersPolicy {
        message: Some(TOO_MANY_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY_MESSAGE.to_string()),
    }
}

/// `TooManyRemoveHeadersInResponseHeadersPolicy`'s message, on the wire: the sentence its sibling
/// quota is refused with ([`TOO_MANY_CUSTOM_HEADERS_IN_RESPONSE_HEADERS_POLICY_MESSAGE`]), naming
/// the list this quota bounds, since the two conditions are one condition over the two header lists
/// a policy states.
///
/// Where it comes from: the recorded refusal of an over-count removal list states this code and
/// this status, and its sentence was fixed against that recording by elimination — the wording
/// below is what the recorded step accepts, and the sibling quota's own sentence is not. It is
/// NOT the sentence the MODEL's documentation of this shape uses for the same condition ("The
/// number of headers in RemoveHeadersConfig in the response headers policy exceeds the maximum.
/// For more information, see Quotas …"), which documents the condition and points at the quota
/// page. Do not "correct" this constant to the documentation sentence.
pub const TOO_MANY_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY_MESSAGE: &str =
    "Your request contains more remove headers in the Response Headers Policy than are allowed.";
