// SPDX-License-Identifier: CC0-1.0

//! What a read answered NOT MODIFIED reports ABOUT the object, beside the validators of the
//! representation the caller already holds.
//!
//! A read whose `If-None-Match` or `If-Modified-Since` shows the caller's copy is the current one
//! is answered 304 with no content at all — "the server generating a 304 response MUST NOT
//! generate content" (RFC 9110 §15.4.5) — but a 304 is not an empty answer: it is how a cache
//! REFRESHES what it holds, so the same section requires the server to "generate any of the
//! following header fields that would have been sent in a 200 (OK) response to the same request:
//! Content-Location, Date, ETag, and Vary; Cache-Control and Expires", and "the stored response
//! is updated with the new field values" (RFC 9111 §4.3.4).
//!
//! RULE: a 304 reports the same METADATA about the version it resolved as the 200 to the same
//! request would, the request's own `response-*` overrides included, and omits only the fields
//! that describe the content it does not send. The caching directives the object was stored with
//! (`Cache-Control`, `Expires`), the descriptors of the stored representation (`Content-Disposition`,
//! `Content-Encoding`, `Content-Language`), the user-defined metadata it holds (the `x-amz-meta-`
//! pairs), the count of its tags and the count of the parts a part-scoped read asked about are
//! properties of the version rather than of the body, so a caller revalidating a cached copy
//! refreshes them; `Content-Type`, `Content-Length` and `Content-Range` describe the
//! representation this answer carries none of, so they are not reported.
//!
//! The values are the ones the matching read reports ([`super::reported_metadata_value`] and
//! [`super::reported_header_value`]), so the 200 and the 304 about one version cannot state its
//! metadata two ways.

use super::Object;

/// The header the tag count travels on, which `GetObjectOutput$TagCount` binds
/// (`smithy_query(query="operation",operation="GetObject")` reports
/// `TagCount: {httpHeader: "x-amz-tagging-count"}`).
pub const TAG_COUNT_HEADER: &str = "x-amz-tagging-count";

/// The header the stored `Expires` travels on, which `GetObjectOutput$Expires` binds (same
/// query: `Expires: {httpHeader: "Expires"}`).
pub const EXPIRES_HEADER: &str = "expires";

/// The header the part count travels on, which `GetObjectOutput$PartsCount` and
/// `HeadObjectOutput$PartsCount` bind (same query: `PartsCount: {httpHeader:
/// "x-amz-mp-parts-count"}`).
pub const PARTS_COUNT_HEADER: &str = "x-amz-mp-parts-count";

/// What the REQUEST a read answers 304 says about the headers that answer carries: the
/// `response-*` overrides it sent, and the part it asked about.
///
/// A 304 answers one REQUEST, so the headers it reports are the ones the 200 to that same request
/// would have carried — "Sets the `Content-Disposition` header of the response", and so on for
/// each `response-*` parameter (`GetObjectRequest$ResponseContentDisposition` and its siblings),
/// and "this value is only returned if you specify `partNumber` in your request"
/// (`$PartsCount`). Every field is the value the matching served read reports for that header,
/// so the two answers cannot disagree.
#[derive(Debug, Clone, Copy, Default)]
pub struct NotModifiedRead<'a> {
    /// What `response-cache-control` asked for, or `None` when the request asked for nothing.
    pub cache_control: Option<&'a str>,
    /// The same for `response-content-disposition`.
    pub content_disposition: Option<&'a str>,
    /// The same for `response-content-encoding`.
    pub content_encoding: Option<&'a str>,
    /// The same for `response-content-language`.
    pub content_language: Option<&'a str>,
    /// The same for `response-expires`, as the TEXT the request sent — the header it sets is
    /// published as a string, so the override is echoed rather than read as an instant.
    pub expires: Option<&'a str>,
    /// The part the read asked about, `None` for a whole-object read — which reports no part
    /// count at all, exactly as the served read does.
    pub part_number: Option<i32>,
}

/// The headers a [`crate::service::wire::NOT_MODIFIED_STATUS`] answer carries ABOUT `object` for
/// the request `read` describes, as `(name, value)` pairs — see the rule above.
///
/// Each pair is reported only for an answer that HAS the thing it states: an object stored with
/// no caching directive and a request that overrode none carries no `Cache-Control`, an object
/// with no pairs carries no `x-amz-meta-` header, "the number of tags, if any, on the object"
/// (`GetObjectOutput$TagCount`) is no count at all for an object with no tag set, and a read that
/// named no part reports no part count — exactly as on the served read.
#[must_use]
pub fn not_modified_object_headers(
    object: &Object,
    read: &NotModifiedRead<'_>,
) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    // Each descriptor as the matching 200 reports it: the request's override where it carried
    // one, and the value the object was stored with otherwise.
    for (header, overridden, stored) in [
        (
            super::CACHE_CONTROL_HEADER,
            read.cache_control,
            object.cache_control.as_deref(),
        ),
        (
            super::CONTENT_DISPOSITION_HEADER,
            read.content_disposition,
            object.content_disposition.as_deref(),
        ),
        (
            super::CONTENT_ENCODING_HEADER,
            read.content_encoding,
            object.content_encoding.as_deref(),
        ),
        (
            super::CONTENT_LANGUAGE_HEADER,
            read.content_language,
            object.content_language.as_deref(),
        ),
        (EXPIRES_HEADER, read.expires, object.expires.as_deref()),
    ] {
        if let Some(value) = overridden.or(stored) {
            headers.push((header.to_string(), super::reported_header_value(value)));
        }
    }
    // "This value is only returned if you specify `partNumber` in your request and the object was
    // uploaded as a multipart upload" (`HeadObjectOutput$PartsCount`) — both conditions, or no
    // count, the same rule the served read reports it by.
    if let Some(count) = read.part_number.and(object.parts_count()) {
        headers.push((PARTS_COUNT_HEADER.to_string(), count.to_string()));
    }
    if let Some(count) = object.tag_count() {
        headers.push((TAG_COUNT_HEADER.to_string(), count.to_string()));
    }
    headers.extend(object.metadata.iter().map(|(name, value)| {
        (
            format!("{}{name}", super::METADATA_HEADER_PREFIX),
            super::reported_metadata_value(value),
        )
    }));
    headers
}
