// SPDX-License-Identifier: CC0-1.0

//! The TRANSPORT an HTTP api's data plane is PUBLISHED on: the core-owned socket this
//! emulator answers an api's `ApiEndpoint` at.
//!
//! `Api$ApiEndpoint` is "the URI of the API … the stage name is typically appended to this
//! URI to form a complete path to a deployed API stage" — an address a CLIENT DIALS with
//! whatever HTTP library it has, not a label it reads. What such a client takes out of the
//! answer is the body AND the fields that say what the body IS, the media type under the name
//! `Content-Type` among them; a client that reads a response's field names as RECEIVED finds
//! a field only under the spelling that was written on the wire.
//!
//! WHO WRITES THAT NAME is the transport, not the handler. A response's field names are held
//! normalised to lower case by the time any handler of this emulator has stated them, so what
//! reaches a client is whatever the HTTP/1.1 encoder serving the connection writes — and the
//! encoder behind this emulator's own front door writes those normalised bytes. An api whose
//! clients are arbitrary HTTP clients therefore cannot be published there.
//!
//! So an HTTP api's data plane is published on a socket of this service's own, which the CORE
//! owns ([`::emulator_server::Listeners::tcp_plaintext`] — the same bind interface
//! (`EMULATOR_BIND_ADDRESS`, loopback unless the operator says otherwise), port range,
//! connection caps, idle timeout and teardown as every other data plane this emulator
//! publishes), served by an HTTP/1.1 server this service configures
//! ([`crate::service::invoke_plane_socket`]) with the encoder's canonical field-name spelling
//! set. A client handed an `ApiEndpoint` on that address reads the media type, the version and
//! every other field of the answer under the name its specification states.
//!
//! ONE socket serves every HTTP api of the account, because the api is named by the PATH: the
//! endpoint announced on it carries the api's own id behind the reserved data-plane marker
//! (`/_aws/execute-api/{api-id}`), which is the addressing this emulator's front door serves
//! an api's data plane at, so a request arriving here is placed on the api its path names and
//! answered by the same records
//! ([`crate::service::invoke_plane_socket`]). That socket also answers for the api's own
//! `execute-api` host for a client that resolves it ([`crate::state::execute_api_host_in_zone`],
//! the addressing `Api$ApiEndpoint` documents), placing such a request on the api its leading
//! label names, exactly as the front door does. The socket is opened by the first api create
//! that needs one (there is nothing to serve before then) and is never re-opened, so a URL a
//! client is holding keeps naming the address that serves it; its life is the store's, and
//! dropping the store closes the port.
//!
//! The address announced is not a NAME: what is published is the `host:port` the core's
//! listener landed on — an address literal on the interface the core binds — with the api's
//! own id behind the reserved data-plane path ([`crate::state::LOCAL_ENDPOINT_PREFIX`], the
//! addressing this socket and this emulator's front door both serve). A client DIALS the
//! published value as it stands, and nothing on the machine this emulator runs on resolves a
//! name this service invented, so a name of its own is announced nowhere — exactly as this
//! service's other core-owned addresses are published
//! ([`super::websocket_transport::announced_endpoint`] for a WebSocket api,
//! `crate::state::portal_preview_url` for a portal's site).
//!
//! ## The api's OWN endpoint, beside the shared plane
//!
//! Naming the api in the PATH composes for a value a client APPENDS to — `Api$ApiEndpoint`, "the
//! stage name is typically appended to this URI" — and composes for nothing else. A value that
//! states ONE AUTHORITY and no path of this emulator's own is what `Api$ApiEndpoint` IS ("of the
//! form `{api-id}.execute-api.{region}.amazonaws.com`"), and what an exported OpenAPI document's
//! Server Object is: a reader of either dials the authority and appends only its own path, and a
//! client that derives an ORIGIN, a `Host`, a cookie domain or a certificate name from it needs
//! a value with no path at all. So every api is given a socket of its own
//! ([`InvokePlaneTransport::own_endpoint`], opened by
//! [`crate::service::api_endpoint_socket::ensure_published`]) whose WHOLE path space is that one
//! api's invoke path, and THAT is the address the api publishes ([`announced_own_endpoint`]) —
//! the same reading a WEBSOCKET api's endpoint already follows, where the socket an api is
//! served on IS that api's whole endpoint. The account's shared plane above stays: it serves
//! every api at the path this emulator's front door serves it at, and it is what an api
//! announces where no socket of its own could be opened.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use ::emulator_server::ResourceListener;
use ::service_common::published_data_planes::PublishedPlanes;

/// The `host:port` a core listener is addressed by — re-exported from the one registry every
/// kind of core-owned socket of this service shares, so a caller of this module reads an
/// address the same way the WEBSOCKET transport does.
pub use super::listener_registry::authority_of;

/// The key the ONE socket of this plane is registered under: the plane is the account's, not
/// one api's, so the registry that keys a socket by its record holds this one under a name of
/// the plane itself.
const PLANE_KEY: &str = "http-api-data-plane";

/// The socket this service publishes every HTTP api's data plane on.
///
/// A field of [`crate::state::ComAmazonawsApigatewayv2Apigatewayv2State`] rather than a store
/// of its own, for the reason the WebSocket transport is one
/// ([`crate::state::websocket_transport`]): the records that say which apis exist and the
/// address those apis announce are read under ONE lock and cannot drift apart.
#[derive(Debug, Default)]
pub struct InvokePlaneTransport {
    /// The listener itself, held in the registry both other kinds of core-owned socket of this
    /// service are kept in ([`super::listener_registry`]). Holding the handle is what keeps the
    /// port open.
    listeners: super::listener_registry::ListenerRegistry,
    /// The socket each api's OWN endpoint is served on, keyed by `ApiId`: the address whose
    /// WHOLE PATH SPACE is that one api's invoke path ([`crate::service::api_endpoint_socket`]),
    /// which is the address an artifact that states ONE authority and no path of its own can
    /// name. Each entry holds the api's socket and the engine-wide record of who answers at its
    /// address, so forgetting the api closes the port AND withdraws the record
    /// ([`OwnEndpoint`]) — an api's socket is the api's, unlike the account's shared plane,
    /// whose record lives as long as the store does.
    own_endpoints: BTreeMap<String, OwnEndpoint>,
    /// The own-endpoint addresses whose api has been DELETED, which keep answering
    /// ([`InvokePlaneTransport::retire_own_endpoint`]): an address a client was handed outlives
    /// the api's records, and the `execute-api` endpoint space answers every address of a
    /// deleted api's endpoint itself (`crate::service::invoke`, the `404`
    /// `{"message":"Not Found"}` that space answers an api id this account no longer holds
    /// with). Each entry is the api's socket and its engine-wide record, kept so the port stays
    /// open and the register keeps naming this service as what answers there; no api resolves at
    /// such an address any more ([`InvokePlaneTransport::own_endpoint`],
    /// [`InvokePlaneTransport::api_of_own_endpoint`]), which is what turns the answer there into
    /// the endpoint space's own.
    ///
    /// Oldest first, and bounded by [`MAX_RETIRED_OWN_ENDPOINTS`].
    retired_own_endpoints: VecDeque<OwnEndpoint>,
}

/// How many own-endpoint addresses of DELETED apis keep answering at once.
///
/// A bound of THIS EMULATOR rather than of AWS: each retired address is a listening socket this
/// process holds, and a process cannot hold one for every api it ever deleted, while AWS answers
/// for a deleted api's endpoint with no socket of its own at all. The addresses retired most
/// recently are the ones kept — they are the ones a client is still holding — and retiring one
/// past the bound closes the port of the address retired longest ago.
pub const MAX_RETIRED_OWN_ENDPOINTS: usize = 32;

/// One api's OWN endpoint: the address it is served at, the engine-wide record that says which
/// service answers there, and the handle whose life the port's is.
pub struct OwnEndpoint {
    /// The `host:port` a client dials, which is what an artifact of the api advertises.
    authority: String,
    /// The engine-wide record of which service answers at [`Self::authority`]
    /// (`service_common::published_data_planes`), withdrawn when this handle is dropped.
    /// `None` on an engine that vends none.
    published: Option<PublishedPlanes>,
    /// The listener itself. Never read: it is held because dropping it closes the port.
    _listener: Arc<ResourceListener>,
}

/// Withdraws the engine-wide record WITH the port: the listener closes when this handle is
/// dropped, so nothing answers at that address any more and a client that dials it must not be
/// routed as though something did — the idiom every service that publishes a per-resource
/// address follows (`service_com_amazonaws_lambda_awsgirapiservice::state::function_url_endpoint`).
impl Drop for OwnEndpoint {
    fn drop(&mut self) {
        if let Some(published) = &self.published {
            published.withdraw(&self.authority);
        }
    }
}

/// By hand, because a `ResourceListener` is a live socket and carries no `Debug` of its own:
/// what is diagnosable about an endpoint is the address it announced.
impl std::fmt::Debug for OwnEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OwnEndpoint")
            .field("authority", &self.authority)
            .finish_non_exhaustive()
    }
}

impl InvokePlaneTransport {
    /// The `host:port` this plane is published at, or `None` while no socket has been opened
    /// for it.
    pub fn published(&self) -> Option<String> {
        self.listeners.authority(PLANE_KEY)
    }

    /// Remember the listener this plane is published on, and answer the `host:port` it landed
    /// on — the authority every api's `ApiEndpoint` is then announced over.
    pub fn remember_listener(&mut self, listener: Arc<ResourceListener>) -> String {
        self.listeners.remember(PLANE_KEY, listener)
    }

    /// The `host:port` `api_id`'s OWN endpoint is served at, or `None` while no socket has been
    /// opened for that api.
    pub fn own_endpoint(&self, api_id: &str) -> Option<String> {
        self.own_endpoints
            .get(api_id)
            .map(|endpoint| endpoint.authority.clone())
    }

    /// The api whose OWN endpoint is served at `authority`, or `None` for an address that is
    /// no api's own.
    ///
    /// The address an api PUBLISHES is that api's data plane, however a request reaches this
    /// process: a client that DIALS the socket is answered by it
    /// ([`crate::service::api_endpoint_socket`]), and a request that arrives at this emulator's
    /// front door naming the same address is placed on the same api
    /// (`crate::service::invoke::resolve`), so the published value answers alike either way.
    /// The account's shared plane above is NOT read here: that address serves every api, and
    /// which one a request there is for is named in its path.
    pub fn api_of_own_endpoint(&self, authority: &str) -> Option<&str> {
        self.own_endpoints
            .iter()
            .find(|(_api_id, endpoint)| endpoint.authority == authority)
            .map(|(api_id, _endpoint)| api_id.as_str())
    }

    /// Remember the listener `api_id`'s own endpoint is served on, RECORD that this service
    /// answers at the address it landed on, and answer that `host:port` — the authority an
    /// artifact of that api advertises it at ([`announced_own_endpoint`]).
    ///
    /// The record and the port are acquired together here and released together in
    /// [`OwnEndpoint`]'s `Drop`, so no address this service published can outlive the socket
    /// answering at it: nobody can read a service off a `host:port`, so the one register such a
    /// reader looks in (`service_common::published_data_planes`) must say nothing about an
    /// address that has gone.
    ///
    /// Any socket this api already held is dropped FIRST, before the new address is recorded, so
    /// the old handle's withdrawal cannot take the record the new one just published — which is
    /// what a port the operating system has handed out a second time would otherwise do.
    pub fn remember_own_endpoint(
        &mut self,
        api_id: &str,
        listener: Arc<ResourceListener>,
        published: Option<PublishedPlanes>,
    ) -> String {
        self.own_endpoints.remove(api_id);
        let authority = authority_of(&listener);
        if let Some(published) = &published {
            published.publish(&authority, crate::ROUTE_KEY);
        }
        self.own_endpoints.insert(
            api_id.to_string(),
            OwnEndpoint {
                authority: authority.clone(),
                published,
                _listener: listener,
            },
        );
        authority
    }

    /// Close the socket `api_id`'s own endpoint was served on, and withdraw the engine-wide
    /// record of it — what a create or import REFUSED after the socket was opened does to the one
    /// it opened. Dropping the handle ([`OwnEndpoint`]) closes the port, severs every connection
    /// that was open on it and forgets the address, so the one that was opened stops answering
    /// and stops being named as this service's.
    ///
    /// For an api that WAS created and is now DELETED, [`Self::retire_own_endpoint`] is the call:
    /// that address was published to a client, which keeps dialling it. This one is for the
    /// address no caller was ever handed.
    ///
    /// The account's shared plane socket is NOT this api's and stays open: every other api of
    /// the account is still published on it.
    pub fn forget_own_endpoint(&mut self, api_id: &str) {
        self.own_endpoints.remove(api_id);
    }

    /// Stop resolving `api_id` at the address its own endpoint was served on, while that address
    /// KEEPS ANSWERING — what a `DeleteApi` does to the address the api published.
    ///
    /// An address a client was handed outlives the api's records: `Api$ApiEndpoint` is a URI a
    /// caller stores and keeps dialling, and the `execute-api` endpoint space answers an address
    /// whose api this account no longer holds ITSELF — the `404` `{"message":"Not Found"}` it
    /// answers every other addressing of a deleted api's endpoint with
    /// (`crate::service::invoke`, where that reading is stated). So the socket is kept and the
    /// api is unbound from it: a request arriving there is placed on the api the socket was
    /// opened for (`crate::service::api_endpoint_socket`), the account holds no such api, and the
    /// endpoint space answers it. Closing the port instead would answer a client dialling that
    /// URI with a refused connection, which is no answer of the endpoint at all.
    ///
    /// Bounded by [`MAX_RETIRED_OWN_ENDPOINTS`]: retiring one past the bound drops the address
    /// retired longest ago, closing its port. An api that held no socket retires nothing.
    pub fn retire_own_endpoint(&mut self, api_id: &str) {
        let Some(endpoint) = self.own_endpoints.remove(api_id) else {
            return;
        };
        self.retired_own_endpoints.push_back(endpoint);
        while self.retired_own_endpoints.len() > MAX_RETIRED_OWN_ENDPOINTS {
            self.retired_own_endpoints.pop_front();
        }
    }
}

/// The address an api's OWN endpoint socket is dialled at: the scheme the api's `ProtocolType`
/// is invoked over ([`crate::state::execute_api_scheme`]) over the `host:port` that socket
/// landed on, and NO path at all.
///
/// This is what an api PUBLISHES as its `Api$ApiEndpoint`, and what an artifact of the api
/// advertises. `Api$ApiEndpoint` is "The URI of the API, of the form
/// `{api-id}.execute-api.{region}.amazonaws.com`. The stage name is typically appended to this
/// URI to form a complete path to a deployed API stage": the value names ONE api in its
/// AUTHORITY and carries no path, so every segment a reader writes under it is the API's. An
/// address serving exactly one api needs no segment to say whose request it is, which is why
/// the socket this value names serves that api's whole path space
/// ([`crate::service::api_endpoint_socket`]) — the same reading a WEBSOCKET api's endpoint
/// already follows, where the socket an api is served on IS that api's whole endpoint. A value
/// of this form is therefore usable wherever an ORIGIN or a `Host` is wanted (a CORS origin a
/// client derives from it, a cookie domain, a certificate name), which a value carrying a path
/// of the emulator's own is not.
///
/// `authority` is the `host:port` the core's listener reports ([`authority_of`]), carried over
/// unchanged, so the value is dialable as it stands.
pub fn announced_own_endpoint(authority: &str, protocol_type: &str) -> String {
    format!(
        "{}://{authority}",
        crate::state::execute_api_scheme(protocol_type)
    )
}

/// The `ApiEndpoint` an HTTP api announces on the ACCOUNT'S SHARED plane socket: the address
/// that socket landed on, with the api's own id behind the reserved data-plane path
/// ([`crate::state::api_data_plane_endpoint`], the one place that spells an announced URI over
/// an address of this emulator).
///
/// The form for an address that serves EVERY api of the account, where a segment has to say
/// which api a request is for: the api's own address ([`announced_own_endpoint`]) is what it
/// publishes as its `Api$ApiEndpoint`, and this is what is announced where no socket of the
/// api's own could be opened — the shared plane still serves it, and appending
/// `/{stage}/{route-path}` to the value is still the complete invoke path.
///
/// `authority` is the `host:port` the core's listener reports ([`authority_of`]), carried over
/// unchanged: the port is the one this plane answers on, and the host is the address the core
/// bound, so the value is dialable as it stands.
pub fn announced_endpoint(authority: &str, api_id: &str) -> String {
    crate::state::api_data_plane_endpoint(authority, api_id, crate::state::HTTP_PROTOCOL_TYPE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the endpoint announced on this plane's socket is the HTTP api scheme over the
    /// ADDRESS that socket landed on — a `host[:port]` a client dials as given, never a name
    /// this emulator minted — with the api named behind the reserved data-plane path.
    #[test]
    fn an_announced_endpoint_names_the_api_under_the_address_its_socket_landed_on() {
        // The rows span what the reading generalises over: the address a core listener
        // reports (an IPv4 literal, a bracketed IPv6 one, a loopback name, an operator's own
        // name, and one carrying no port at all) and the api id.
        let cases: &[(&str, &str, &str)] = &[
            (
                "127.0.0.1:34567",
                "abc1230000",
                "https://127.0.0.1:34567/_aws/execute-api/abc1230000",
            ),
            (
                "[::1]:8443",
                "zzz9990000",
                "https://[::1]:8443/_aws/execute-api/zzz9990000",
            ),
            (
                "localhost:9297",
                "0123456789",
                "https://localhost:9297/_aws/execute-api/0123456789",
            ),
            (
                "127.0.0.42:41",
                "mixedcase00",
                "https://127.0.0.42:41/_aws/execute-api/mixedcase00",
            ),
            (
                "127.0.0.1",
                "abc1230000",
                "https://127.0.0.1/_aws/execute-api/abc1230000",
            ),
        ];
        for (authority, api_id, expected) in cases {
            let announced = announced_endpoint(authority, api_id);
            assert_eq!(
                announced, *expected,
                "case {authority:?}: expected {expected:?}, got {announced:?}"
            );
            // The authority a client dials is the address the socket landed on, carried over
            // unchanged: a published address is dialled AS GIVEN, so no label of it is this
            // service's to mint.
            let dialled = announced
                .split_once("://")
                .map(|(_scheme, rest)| rest.split('/').next().unwrap_or_default())
                .unwrap_or_default();
            assert_eq!(
                dialled, *authority,
                "case {authority:?}: expected the socket's own address, got {dialled:?}"
            );
            // And the api is recoverable from the path, which is where this form names it, so
            // appending the stage name reaches a deployed stage of THIS api.
            let path = announced
                .split_once("://")
                .and_then(|(_scheme, rest)| rest.find('/').map(|at| rest[at..].to_string()))
                .unwrap_or_default();
            assert_eq!(
                path,
                format!(
                    "/{}/{}/{api_id}",
                    crate::state::LOCAL_ENDPOINT_PREFIX,
                    crate::state::EXECUTE_API_LABEL
                ),
                "case {authority:?}: expected the api behind the reserved data-plane path, got \
                 {path:?}"
            );
        }
    }

    /// RULE: the address an api's OWN endpoint socket is advertised at is the scheme that api
    /// is dialled over, the `host:port` its socket landed on, and NO path at all — so a reader
    /// that appends one base path to it addresses the api and nothing of this emulator's own.
    #[test]
    fn an_own_endpoint_is_the_sockets_address_with_no_path_of_the_emulators_own() {
        // The rows span what the reading generalises over: the address a core listener reports
        // (an IPv4 literal, a bracketed IPv6 one, a loopback name, and one carrying no port at
        // all) and the two values `ProtocolType` holds, whose schemes differ.
        let cases: &[(&str, &str, &str)] = &[
            (
                "127.0.0.1:34567",
                crate::state::HTTP_PROTOCOL_TYPE,
                "https://127.0.0.1:34567",
            ),
            (
                "[::1]:8443",
                crate::state::HTTP_PROTOCOL_TYPE,
                "https://[::1]:8443",
            ),
            (
                "localhost:9297",
                crate::state::HTTP_PROTOCOL_TYPE,
                "https://localhost:9297",
            ),
            (
                "127.0.0.1",
                crate::state::HTTP_PROTOCOL_TYPE,
                "https://127.0.0.1",
            ),
            (
                "127.0.0.1:34567",
                crate::state::WEBSOCKET_PROTOCOL_TYPE,
                "wss://127.0.0.1:34567",
            ),
        ];
        for (authority, protocol_type, expected) in cases {
            let announced = announced_own_endpoint(authority, protocol_type);
            assert_eq!(
                announced, *expected,
                "case {authority:?} / {protocol_type}: expected {expected:?}, got {announced:?}"
            );
            // The whole value is the scheme and the address: appending a base path to it names
            // a path of the API's, because no segment of this emulator's own stands in between.
            let after_scheme = announced
                .split_once("://")
                .map(|(_scheme, rest)| rest)
                .unwrap_or_default();
            assert_eq!(
                after_scheme, *authority,
                "case {authority:?} / {protocol_type}: expected the socket's own address and no \
                 path, got {after_scheme:?}"
            );
        }
    }
}
