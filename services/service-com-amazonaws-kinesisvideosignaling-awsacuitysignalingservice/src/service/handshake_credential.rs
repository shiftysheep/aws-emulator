// SPDX-License-Identifier: CC0-1.0

//! The credential an opening handshake against a channel's announced `wss://` address
//! presents, and whether it VERIFIED.
//!
//! The emulator's front door verifies a signed request before any service serves it: the
//! router asks its own authenticator, and a request whose signature does not check out never
//! reaches a handler. It does that for a request that resolves to an OPERATION — and a
//! connection to the channels' signaling socket resolves to none by construction, because
//! that socket is one this service opened through the core's listener surface
//! ([`crate::state::wss_endpoint`]) rather than a route of the emulator's own endpoint. This
//! surface therefore has to ask the SAME question itself, before it attaches anything: a peer
//! admitted here reads every message the channel routes to the side it holds.
//!
//! What it asks is what the real signaling endpoint is reached with: the SigV4 credential the
//! handshake presents — the query a presigned signaling URL carries, which is how the Kinesis
//! Video Streams WebRTC SDKs open this connection, or the `Authorization` header a signing
//! client writes instead. A handshake presenting neither is refused, and so is one whose
//! signature does not verify.
//!
//! Two configurations, and the answer tracks the front door in both, as it does wherever this
//! shape is used in the fleet (see
//! `service-com-amazonaws-mailmanager-mailmanagersvc`'s `service::upload_credential`):
//!
//! * request authentication ON: the signature is verified here, by the emulator's OWN
//!   authenticator against the key pair this process publishes, exactly as the router
//!   verifies a modelled operation's;
//! * request authentication OFF: nothing verifies a signature anywhere in the emulator, so
//!   the credential is read here as the front door reads it, by the presentation it carries.
//!
//! Which of the two it is, is asked of the PROCESS — the switch the emulator's own boot path
//! records before any router is built — because a native socket carries no handle onto the
//! emulator serving the connection, and the process-wide switch is then all there is to ask.
//!
//! WHICH channel an admitted connection may then join, and as which side of it, is a separate
//! question, asked after this one and answered from the registry and the address the
//! connection arrived at ([`super::wss`]).

use ::emulator_server::{RequestAuthenticator, SigV4Authenticator};

/// The handshake request the WebSocket implementation parsed, as it hands it to the
/// decision: a `GET` carrying the presigned query and the headers the client sent.
type HandshakeRequest = ::http::Request<()>;

/// The method an RFC 6455 opening handshake is made with, and so the method its signature
/// covers.
const HANDSHAKE_METHOD: &str = "GET";

/// Whether `request` presents a credential this data plane may serve a channel's peer for.
///
/// The scope it is signed under is this endpoint's own signing name (`crate::ROUTE_KEY`),
/// which is what a client signing a signaling URL of this family signs for.
#[must_use]
pub(crate) fn admits(request: &HandshakeRequest) -> bool {
    // Which presentations carry a SigV4 credential at all is the workspace's one reading of
    // it, so this surface and the front door agree on what counts as presenting one.
    let presents = ::service_common::sigv4_presentation::presents_a_credential(
        request
            .headers()
            .get(::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok()),
        request.uri().query(),
    );
    if !presents {
        return false;
    }
    if !::emulator_server::request_authentication::authentication_enabled() {
        return presents;
    }
    // Past this guard the emulator DOES check signatures, so a handshake this surface cannot
    // check one for is not admitted: the fail-closed direction.
    let Some(authenticator) = SigV4Authenticator::minted_credentials() else {
        return false;
    };
    let Some(parts) = signed_parts(request) else {
        return false;
    };
    // The credentials such a URL could have been signed with: this process's published key
    // pair, which is what a client of this emulator signs with. A credential an operation
    // created signs a request to a modelled operation, never a connection to this socket, so
    // the store it would be looked up in is the empty one.
    authenticator
        .verify(
            &parts,
            // An opening handshake carries no body, so there is no payload under the
            // signature either.
            &[],
            crate::ROUTE_KEY,
            &::emulator_server::CredentialStore::default(),
        )
        .is_ok()
}

/// The handshake AS IT ARRIVED, in the form the authenticator verifies: its method, its
/// request target and its headers, which are what a signature covers beside the body.
///
/// Rebuilt rather than converted because the authenticator reads a request's `Parts` and the
/// implementation hands the decision the whole request; a handshake this rebuild cannot take
/// apart is one no signature could be checked over, and is admitted by nothing.
fn signed_parts(request: &HandshakeRequest) -> Option<::http::request::Parts> {
    let mut rebuilt = ::http::Request::builder()
        .method(HANDSHAKE_METHOD)
        .uri(request.uri());
    for (name, value) in request.headers() {
        rebuilt = rebuilt.header(name, value);
    }
    Some(rebuilt.body(()).ok()?.into_parts().0)
}

#[cfg(test)]
mod tests {
    //! What [`admits`] answers where the emulator VERIFIES signatures, which no wire suite of
    //! this crate reaches: a router of a test registers no authenticator, so the switch those
    //! suites run under is the off one.

    use super::*;
    use ::emulator_server::request_authentication::{presign_url, PresignTarget};
    use ::std::time::{Duration, SystemTime};

    /// The endpoint a channel's signaling socket is announced at, and the host a client
    /// presents it to.
    const ENDPOINT: &str = "http://127.0.0.1:9311";
    const HOST: &str = "127.0.0.1:9311";

    /// The region a handshake of these rows is signed for.
    const REGION: &str = "us-west-2";

    /// The channel a handshake names, as a client writes it into the query the signature
    /// covers.
    const CHANNEL_ARN: &str =
        "arn:aws:kinesisvideo:us-west-2:123456789012:channel/demo/1700000000";

    /// A signaling URL as a presigning client opens this socket with: the same signer the
    /// framework's own `UrlSigner` uses, with the key pair this process publishes, for the
    /// `GET` an opening handshake is made with.
    fn presigned(query: &[(&str, &str)], signed_at: SystemTime, expires_secs: u64) -> String {
        let keys = SigV4Authenticator::for_this_process();
        let target = PresignTarget {
            endpoint: ENDPOINT,
            method: HANDSHAKE_METHOD,
            signing_name: crate::ROUTE_KEY,
            region: REGION,
            path: "/",
            query,
            headers: &[],
        };
        presign_url(
            &target,
            &keys.access_key_id,
            &keys.secret_access_key,
            signed_at,
            expires_secs,
        )
        .expect("the signaling URL must sign")
    }

    /// The handshake a client makes of such a URL: the target and the host it names, and
    /// nothing else.
    fn handshake(url: &str) -> HandshakeRequest {
        let target = url.strip_prefix(ENDPOINT).unwrap_or(url);
        ::http::Request::builder()
            .method(HANDSHAKE_METHOD)
            .uri(target)
            .header("host", HOST)
            .body(())
            .expect("the handshake is well formed")
    }

    /// RULE: where the emulator verifies signatures, this surface admits the presigned
    /// signaling URL this emulator's own keys signed, as a client opens one — and nothing
    /// else.
    ///
    /// The rows span what the rule generalises over: the URL as signed, the ways a presented
    /// one is not it (the signature rewritten, the query the signature covers changed, the
    /// presigning query dropped), and a window that has already elapsed.
    #[test]
    fn a_presigned_signaling_url_verifies_and_an_altered_one_does_not() {
        let now = SystemTime::now();
        let signed = presigned(&[("X-Amz-ChannelARN", CHANNEL_ARN)], now, 3600);
        let altered_signature = {
            let (head, signature) = signed
                .rsplit_once("X-Amz-Signature=")
                .expect("a presigned URL states its signature");
            let mut rewritten = signature.to_string();
            let last = rewritten.pop().unwrap_or('0');
            rewritten.push(if last == '0' { '1' } else { '0' });
            format!("{head}X-Amz-Signature={rewritten}")
        };
        // The parameter the signature covers, dropped: what is sent is then not what was
        // signed.
        let without_the_channel = {
            let (target, query) = signed.split_once('?').expect("a presigned URL has a query");
            let kept: Vec<&str> = query
                .split('&')
                .filter(|item| !item.starts_with("X-Amz-ChannelARN="))
                .collect();
            format!("{target}?{}", kept.join("&"))
        };
        let unsigned = format!("{ENDPOINT}/?X-Amz-ChannelARN={CHANNEL_ARN}");
        let expired = presigned(
            &[("X-Amz-ChannelARN", CHANNEL_ARN)],
            now.checked_sub(Duration::from_secs(7200))
                .unwrap_or(SystemTime::UNIX_EPOCH),
            3600,
        );
        let rows: [(&str, &str, bool); 5] = [
            ("the URL as signed", signed.as_str(), true),
            ("its signature rewritten", altered_signature.as_str(), false),
            ("the channel it was signed for dropped", without_the_channel.as_str(), false),
            ("no presigning query at all", unsigned.as_str(), false),
            ("a window that has elapsed", expired.as_str(), false),
        ];

        // The switch is restored BEFORE anything is asserted, so a failing row cannot leave
        // this process verifying signatures for the rest of the suite.
        ::emulator_server::set_authentication(true);
        let answered: Vec<(&str, bool, bool)> = rows
            .iter()
            .map(|(case, url, expected)| (*case, admits(&handshake(url)), *expected))
            .collect();
        ::emulator_server::set_authentication(false);

        for (case, admitted, expected) in answered {
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected the handshake to be admitted = {expected}, got \
                 {admitted}"
            );
        }
    }

    /// With nothing verifying signatures anywhere in the emulator, the surface reads the
    /// credential as the front door does — by the presentation it carries.
    #[test]
    fn with_signatures_unverified_the_presentation_is_what_is_read() {
        let signed = presigned(&[("X-Amz-ChannelARN", CHANNEL_ARN)], SystemTime::now(), 3600);
        assert!(
            admits(&handshake(&signed)),
            "a handshake carrying the presigning query must be admitted"
        );
        assert!(
            !admits(&handshake(&format!(
                "{ENDPOINT}/?X-Amz-ChannelARN={CHANNEL_ARN}"
            ))),
            "a handshake presenting no credential at all must not be admitted"
        );
    }
}
