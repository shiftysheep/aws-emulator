// SPDX-License-Identifier: CC0-1.0

//! The ONE SigV4 signer the suites of this test binary share.
//!
//! Every suite that drives the emulator with request authentication ON signs each request the
//! way an SDK does: the published key pair over the request's method, URI, headers and body, in
//! the `Authorization` header the front door verifies. That is one routine, and a copy of it per
//! suite is the same signing code compiled into this crate's ONE integration-test binary as many
//! times as there are suites — which is what that binary's size budget is spent on, and the
//! merge gate refuses a fix while its code reaches further than the x86-64 link limit.
//!
//! So the routine lives here once and every suite calls it. A suite keeps its own call shape —
//! which signing name and Region it signs for, which headers and body form its service's
//! protocol takes — and hands the built request to [`signed_request`].
//!
//! A request that already declares its own `x-amz-content-sha256` is signed over THAT digest
//! rather than over the bytes read again: the header is what the service verifies the body
//! against, so a client that states one (an Amazon S3 call, a chunked upload) has the signature
//! cover the value it stated. A request that declares none is signed over its bytes, which is
//! what every other protocol's client does.

use std::time::SystemTime;

/// Sign `request` for `signing_name` in `region` with the key pair `key_id`/`secret`, and answer
/// it carrying the `Authorization` header that signature belongs in.
///
/// The secret is used to sign and is never written to a file, a log or a response.
pub(crate) fn signed_request(
    request: http::Request<Vec<u8>>,
    signing_name: &str,
    region: &str,
    key_id: &str,
    secret: &str,
) -> http::Request<Vec<u8>> {
    signed_session_request(request, signing_name, region, key_id, secret, None)
}

/// The same signature for a TEMPORARY credential: its security token travels with the key pair,
/// as an SDK holding a vended session sends one, and `None` is a long-term key pair.
///
/// One routine for both, for the reason this module's header gives: a copy per suite is the same
/// signing code compiled into this binary once per suite.
pub(crate) fn signed_session_request(
    mut request: http::Request<Vec<u8>>,
    signing_name: &str,
    region: &str,
    key_id: &str,
    secret: &str,
    session_token: Option<String>,
) -> http::Request<Vec<u8>> {
    use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
    use aws_sigv4::sign::v4::SigningParams;

    let identity = aws_credential_types::Credentials::new(
        key_id,
        secret,
        session_token,
        None,
        "the key pair this emulator published",
    )
    .into();
    let params = SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name(signing_name)
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("the signing parameters are complete")
        .into();
    let (method, uri) = (request.method().to_string(), request.uri().to_string());
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    // The digest the request itself declares wins over the bytes, for the reason this module's
    // header gives.
    let declared = headers
        .iter()
        .find(|(name, _)| name == "x-amz-content-sha256")
        .map(|(_, value)| value.clone());
    let borrowed = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()));
    let bytes = SignableBody::Bytes(request.body());
    let body = declared.map_or(bytes, SignableBody::Precomputed);
    let signable =
        SignableRequest::new(&method, &uri, borrowed, body).expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);
    request
}
