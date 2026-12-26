// SPDX-License-Identifier: CC0-1.0

//! What every PRESIGNED DOWNLOAD this service hands an address out for has in common: how a
//! request is read as one of those addresses, and how the bytes at one are answered.
//!
//! An operation whose output names a location a client follows next — `SystemLogsUrl`, "The URL
//! to download the system logs for the session", the same member for a job run, and the
//! dashboard address a session's monitoring URL points at — is served by a route of its own
//! ([`super::session_system_logs`], [`super::job_run_system_logs`],
//! [`super::session_dashboard`]), claimed through
//! [`smithy_server_runtime::Service::override_operation`] because the model binds no operation
//! to such a path. What those routes share is read HERE, in one place: the method and the SigV4
//! query presentation that make a request one of this service's presigned downloads, the view of
//! the path the signer built the address from, and the envelope an answer carries.
//!
//! Nothing here decides WHICH resource an address may reach: that is decided by the address
//! itself, against the store that minted it, in the route that serves it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;

/// The method such an address is followed with, which is the method it was signed for.
pub(super) const FETCH_METHOD: &str = "GET";

/// The media type an answer that is not the document itself carries: the address is followed by
/// a plain HTTP client rather than by an AWS SDK, so a miss is a line of text and no API error
/// envelope.
pub const PLAIN_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// The path segments of `req` when it IS one of this service's presigned downloads, and `None`
/// when it is not one at all.
///
/// Two things make it one: the method the address was signed for, and the SigV4 QUERY
/// presentation of a presigned request for this service, read through the shared reading of one
/// (`service_common::sigv4_presentation`). The signature and the expiry window that
/// presentation carries are verified by the framework's own request authentication before a
/// route runs; this only decides whether the request LOOKS like one of those downloads.
///
/// The segments are percent-DECODED the way a path label is decoded (the shared reading,
/// `service_common::percent_decode_path_label`) — the same view of a path the signer built the
/// address from, so a name or an id that had to be encoded names the same resource here as in
/// the record.
pub fn presigned_download_segments(req: &RtRequest, signing_name: &str) -> Option<Vec<String>> {
    if req.method() != FETCH_METHOD {
        return None;
    }
    let uri: ::http::Uri = req.uri().parse().ok()?;
    if !::service_common::sigv4_presentation::presigned_presentation_is_complete(
        &uri,
        signing_name,
        ::std::time::SystemTime::now(),
    ) {
        return None;
    }
    Some(decoded_segments(req.uri()))
}

/// The path segments of `uri`, percent-DECODED — see [`presigned_download_segments`].
///
/// `pub(super)`: the refusal these addresses are turned away with reads the same view of the
/// path ([`super::presigned_download_refusal`]), so the route that serves an address and the
/// refusal that turns a caller away from it cannot disagree about which requests belong to the
/// download plane.
pub(super) fn decoded_segments(uri: &str) -> Vec<String> {
    ::service_common::request_path(uri)
        .strip_prefix('/')
        .unwrap_or_default()
        .split('/')
        .map(::service_common::percent_decode_path_label)
        .collect()
}

/// One answer of such a route: the bytes, their media type and their length.
pub fn answer(status: u16, media_type: &str, body: Vec<u8>) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(answered_status(status), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", media_type.to_string());
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status such a route answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn answered_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("a served address answers constant statuses")
}
