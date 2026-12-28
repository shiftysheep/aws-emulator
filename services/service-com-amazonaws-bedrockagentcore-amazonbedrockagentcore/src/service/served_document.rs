// SPDX-License-Identifier: CC0-1.0

//! The ONE answer composer the two surfaces of this service that no modelled operation describes
//! share: the user-authorization page of an OAuth2 resource-token flow
//! ([`super::resource_token_auth_consent`]) and the live view of a browser session
//! ([`super::browser_live_view`]).
//!
//! Neither is a modelled operation, so neither is serialized by this service's wire protocol:
//! each composes its own response. What both need of it is the same — a document under a status,
//! as the media type it is, with the body omitted for the `HEAD` that asks only what is there
//! while the size of the document itself is still reported — so it is written once here rather
//! than once per surface, where the two could drift on a header.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;

/// One answer of a surface of this service the model binds no operation to: `document` under
/// `status` as the `media_type` it is, with the body omitted for a `HEAD` (`body_wanted` false).
///
/// `None` only when `status` is not a status code at all, which none of these surfaces' statuses
/// is.
pub fn served_document(
    status: u16,
    media_type: &str,
    document: &[u8],
    body_wanted: bool,
) -> Option<RtResponse> {
    let body = if body_wanted {
        document.to_vec()
    } else {
        Vec::new()
    };
    let mut response = RtResponse::new(StatusCode::try_from(status).ok()?, SdkBody::from(body));
    let headers = response.headers_mut();
    headers.insert("content-type", media_type.to_string());
    // The size of the document itself, which is what a `HEAD` of it reports with no body.
    headers.insert("content-length", document.len().to_string());
    // The document is served from this emulator's own origin, so the type it announces is the
    // only type it may be treated as.
    headers.insert("x-content-type-options", "nosniff");
    Some(response)
}
