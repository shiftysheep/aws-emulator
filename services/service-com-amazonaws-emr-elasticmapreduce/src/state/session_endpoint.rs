// SPDX-License-Identifier: CC0-1.0

//! How a client REACHES one Spark Connect session: the endpoint it dials and the
//! time-limited token it presents, one concern of this service's state.
//!
//! `GetSessionEndpoint` "returns the Spark Connect endpoint URL and a time-limited
//! authentication token for the specified session. Use the endpoint and token to connect a
//! PySpark client to the session. Call this operation again when the token expires to
//! obtain a new one." (its Smithy doc.) Three rules follow from that sentence, and this
//! module states each of them once:
//!
//! * a client connects to a session that is UP, so a session that has not reached a ready
//!   state ([`super::is_ready_session_state`]) has no endpoint to connect to and the call
//!   is refused for the state the session is actually in
//!   ([`session_not_ready_for_endpoint_message`]);
//! * the endpoint is an address the caller then DIALS, so it is the base URL this emulator
//!   ANSWERS on for the request being served ([`session_server_url`]) — never a host AWS
//!   publishes its own endpoints at, and never the local bind socket of a request that
//!   reached this process somewhere else;
//! * the token is a SECRET handed to that caller, minted per call and good for a bounded
//!   span ([`mint_session_auth_token`], [`SESSION_AUTH_TOKEN_VALIDITY`]), which is what
//!   "call this operation again when the token expires" asks of a client.
//!
//! What this module does NOT hold is the session's data plane: no Spark Connect server of
//! this emulator speaks the Spark Connect protocol behind the address it reports, so the
//! credentials `Credentials` carries — "used to authenticate with the Spark Connect server
//! when connecting directly over VPC peering", the pair that goes with a session's
//! `Session$ServerUrl` — authenticate to no such server here and are reported by none. The
//! ADDRESS a session is reached at is this emulator's own, and it is ONE address: the value
//! every read of a session reports ([`session_server_url`]) is the endpoint this operation
//! answers with, because this process is the one place a client of that session arrives at —
//! one server for every session of it, the way one process serving a whole surface answers
//! for every resource of it.

use super::*;

/// How long the authentication token one call issues is good for.
///
/// CHOSEN, not an AWS duration: AWS documents only that `AuthTokenExpirationTime` is "the
/// time at which the authentication token expires. After this time, call
/// GetSessionEndpoint again to obtain a new token"
/// (`GetSessionEndpointOutput$AuthTokenExpirationTime` doc) and names no span, so this is a
/// bounded token lifetime of this emulator's own — the same hour a cluster's session
/// credentials are good for ([`SESSION_CREDENTIALS_LIFETIME`]), long enough for an
/// interactive session and short enough to be time-limited.
pub const SESSION_AUTH_TOKEN_VALIDITY: Duration = SESSION_CREDENTIALS_LIFETIME;

/// How many characters of the store's secret the authentication token keeps.
///
/// CHOSEN: 64 characters, the same length the browser token of a presigned application-UI
/// URL keeps ([`PRESIGNED_URL_TOKEN_LEN`]), which carries far more entropy than one
/// session connection needs.
const SESSION_AUTH_TOKEN_LEN: usize = PRESIGNED_URL_TOKEN_LEN;

/// How `GetSessionEndpoint` refuses a session that has not reached a ready state.
///
/// Recorded behavior for the text: fixed apart from two variable parts — the session the
/// request named and the `SessionState` that session is in at the call, read off this
/// emulator's own record rather than off the request.
pub fn session_not_ready_for_endpoint_message(session_id: &str, state: &str) -> String {
    format!("GetSessionEndpoint is not supported because Session {session_id} is in {state} state.")
}

/// The refusal `GetSessionEndpoint` answers a session that is not ready with: that sentence
/// under the client error the operation models.
///
/// No `ErrorCode`: Amazon EMR publishes no discriminator for this class, the way the rest
/// of the session surface's state refusals carry none
/// ([`sessions_not_enabled`]).
pub fn session_not_ready_for_endpoint(session_id: &str, state: &str) -> InvalidRequestException {
    InvalidRequestException {
        error_code: None,
        message: Some(session_not_ready_for_endpoint_message(session_id, state)),
    }
}

/// The address of the server a client of a session CONNECTS to, for the request `ctx` is
/// answering: the base URL this emulator answers on, and nothing beyond it.
///
/// It is what both members of this service's session surface carry — `Session$ServerUrl`,
/// "the Spark Connect server URL for the session. Use this URL with the `Credentials`
/// returned by `GetSessionEndpoint` to connect directly to the session over VPC peering",
/// and `GetSessionEndpointOutput$Endpoint`, "the Spark Connect endpoint URL to use in the
/// PySpark client" (their docs) — because this process is the one place a client of any of
/// its sessions arrives at: AWS reports a direct address beside the endpoint a caller is
/// handed with a token, and here the two report that one address and differ in what goes WITH
/// it, the endpoint read minting the token.
///
/// Two things settle the value, and each is the tree's one reading of its question:
///
/// * WHERE this emulator answers for this request
///   ([`::service_common::data_plane_addressing::announced_emulator_base`]), which is the
///   reading this service's cluster surface named a master node by until that member became
///   the node's own private DNS name ([`super::ClusterRecord::master_public_dns_name`]):
///   the endpoint the request ADDRESSED when it addressed this emulator's own — a client
///   configured with one endpoint resolves nothing else, so it is handed back the very address
///   it is already talking to — else the address a forwarding front end states the client
///   dialled, else the address this process is SERVED at, which is what an in-process call of
///   another service and a caller that addressed one of AWS's own hosts are told. So the value
///   is the address the request was SERVED on rather than the socket this process happens to
///   be bound to.
/// * that the value is a SERVER's address and carries no resource path under it: a client
///   reads it and opens a CONNECTION to it, and the address of a server is a host and a port.
///   AWS writes this class of value as the bare address too — the sibling service whose model
///   constrains the same member spells it `sc://` and nothing else
///   (`com.amazonaws.glue#SessionEndpoint$Url` is `@pattern("^sc://.*$")`,
///   `smithy_query(query="shape", shape="SessionEndpoint")` on that service's model).
///
/// The address is this emulator's own because a client reads the value and then CONNECTS: one
/// derived from a host AWS publishes its own endpoints at resolves nowhere near this process
/// or, worse, at genuine AWS infrastructure, taking that client out of the emulated
/// environment carrying the credentials it is holding. An address a request states is at most
/// the 255 characters a host may carry
/// (`::service_common::data_plane_addressing::is_host_shaped`), so the value stays far inside
/// the bound both members declare (`XmlString`, len 0..10280).
///
/// What answers AT that address is this emulator's own API: it serves this service's control
/// plane and runs no Spark Connect server, so a client that dials it reaches this emulator
/// rather than a Spark Connect server — which is what the module docs state the session data
/// plane of this emulator is.
pub fn session_server_url(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    announced_session_server_url(ctx.parts(), ctx.endpoint().as_str())
}

/// [`session_server_url`] for the request `parts` and the base `served_base` this process
/// reports for itself, which is what [`::smithy_server_runtime::OperationContext::endpoint`]
/// answers.
///
/// The whole of the value is composed here; the function above only reads the two off the
/// context, so a case can state an address and read what this service publishes for it.
pub fn announced_session_server_url(
    parts: &::http::request::Parts,
    served_base: &str,
) -> String {
    ::service_common::data_plane_addressing::announced_emulator_base(parts, served_base)
}

/// A fresh authentication token for connecting a client to one session's endpoint, or
/// `None` when the store minted no secret.
///
/// The token authenticates to the SESSION endpoint, not to this emulator, so it is minted
/// and then removed again the way every other non-SigV4 secret this crate vends is
/// ([`mint_store_secret`]): the caller gets the secret, the emulator keeps no credential it
/// would accept, and nothing accumulates per call. Nothing of the request, of the session
/// or of the clock enters it, so one call's token is never predictable from another's.
pub fn mint_session_auth_token(store: &::emulator_server::CredentialStore) -> Option<String> {
    mint_store_secret(store, SESSION_AUTH_TOKEN_LEN)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The longest address either session member may report: the bound they declare
    /// (`Session$ServerUrl` and `GetSessionEndpointOutput$Endpoint` both target `XmlString`,
    /// len 0..10280).
    const SESSION_ENDPOINT_MAX_CHARS: usize = 10_280;

    /// The request `parts` a case states its addressing in: the `host` field a client wrote,
    /// and the fields a forwarding front end adds.
    fn addressed(fields: &[(&str, &str)]) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("POST").uri("/");
        for (field, stated) in fields {
            builder = builder.header(*field, *stated);
        }
        builder
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0
    }

    /// One row: the addressing a request states, the base this process reports for itself,
    /// and the address this service must then publish for a session's server.
    struct Row {
        case: &'static str,
        addressing: &'static [(&'static str, &'static str)],
        served_base: &'static str,
        expected: &'static str,
    }

    /// RULE: the address a session's server is reported at is the base URL this emulator
    /// answers on for the request being served — the endpoint that request addressed, else
    /// the address a forwarding front end states the client dialled, else the address this
    /// process is served at — and nothing beyond it.
    ///
    /// The rows span where the request states that address and the form it takes: a loopback
    /// socket, loopback by name, a bracketed IPv6 literal, an address a front end states, one
    /// of AWS's own hosts (which leaves the served address standing), and a request that
    /// states no address at all on a process served nowhere.
    #[test]
    fn the_address_a_session_server_is_reported_at_is_the_base_this_emulator_answers_on() {
        let rows = [
            Row {
                case: "a loopback socket",
                addressing: &[("host", "127.0.0.1:9297")],
                served_base: "https://127.0.0.1:9297",
                expected: "https://127.0.0.1:9297",
            },
            Row {
                case: "loopback by name, on a process served elsewhere",
                addressing: &[("host", "localhost:39355")],
                served_base: "https://127.0.0.1:9297",
                expected: "https://localhost:39355",
            },
            Row {
                case: "a bracketed IPv6 literal",
                addressing: &[("host", "[::1]:8443")],
                served_base: "https://127.0.0.1:9297",
                expected: "https://[::1]:8443",
            },
            Row {
                case: "an address a front end states the client dialled it at",
                addressing: &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "198.51.100.7"),
                    ("x-forwarded-port", "8443"),
                ],
                served_base: "https://127.0.0.1:9297",
                expected: "https://198.51.100.7:8443",
            },
            Row {
                case: "a client that resolves AWS's own hosts",
                addressing: &[("host", "elasticmapreduce.us-east-1.amazonaws.com")],
                served_base: "https://127.0.0.1:9297",
                expected: "https://127.0.0.1:9297",
            },
            Row {
                case: "a request stating no address, on a process served nowhere",
                addressing: &[],
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                expected: ::smithy_server_runtime::UNSERVED_URL_BASE,
            },
        ];
        for row in rows {
            let case = row.case;
            let url = announced_session_server_url(&addressed(row.addressing), row.served_base);
            assert_eq!(
                url, row.expected,
                "case {case:?}: expected {:?}, got {url:?}",
                row.expected
            );
            // The scheme and the authority, with nothing under them: the value names a
            // server, which is a host and a port.
            let authority = ::service_common::data_plane_addressing::url_authority(&url);
            assert!(
                !authority.is_empty() && !authority.contains('/'),
                "case {case:?}: the address of a server carries no path, got {url:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                    ::service_common::data_plane_addressing::host_only(authority)
                ),
                "case {case:?}: no address of this emulator names a host AWS publishes its \
                 own endpoints at, got {url:?}"
            );
            assert!(
                url.chars().count() <= SESSION_ENDPOINT_MAX_CHARS,
                "case {case:?}: expected at most {SESSION_ENDPOINT_MAX_CHARS} characters, \
                 got {} characters",
                url.chars().count()
            );
        }
    }

    /// RULE: the longest address a request may state at all still composes a value inside the
    /// bound both members declare.
    #[test]
    fn the_longest_address_a_request_may_state_stays_inside_the_modelled_bound() {
        // The longest value the shared reading of an address admits (`is_host_shaped`: at
        // most 255 characters), which is how far a request can push the announced value.
        let longest = "1.".repeat(126) + "1.1";
        assert!(
            ::service_common::data_plane_addressing::is_host_shaped(&longest),
            "the longest address a request may state is host-shaped, got {} characters",
            longest.len()
        );
        let url = announced_session_server_url(
            &addressed(&[("host", longest.as_str())]),
            "https://127.0.0.1:9297",
        );
        assert!(
            url.chars().count() <= SESSION_ENDPOINT_MAX_CHARS,
            "expected at most {SESSION_ENDPOINT_MAX_CHARS} characters, got {} characters \
             in {url:?}",
            url.chars().count()
        );
    }
}
