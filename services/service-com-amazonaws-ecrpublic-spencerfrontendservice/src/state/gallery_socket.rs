// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS this gallery's registry API is published at, and the socket that answers there.
//!
//! `Registry$registryUri` and `Repository$repositoryUri` are values a CLIENT DIALS: it splits
//! the authority out of either, opens a connection to it and speaks the OCI Distribution v2 API
//! against it ([`super::gallery_plane`]). So the authority both members lead with has to name an
//! address this process really answers THAT API on — and that is what this module opens: a
//! socket of the gallery's own, bound by the CORE
//! ([`::emulator_server::Listeners::tcp_plaintext`] — the same bind interface
//! (`EMULATOR_BIND_ADDRESS`, loopback unless the operator says otherwise), port range,
//! connection caps, idle timeout and teardown as every other data plane this emulator
//! publishes), served by an HTTP/1.1 server this plane configures.
//!
//! What is PUBLISHED is this gallery's own universal prefix written over the ZONE and the PORT
//! of that socket ([`super::registry_address::gallery_authority_served_at`]): the value is READ
//! for the labels that say it is a public registry as much as it is dialled, and the zone a
//! loopback-served socket is announced in is the one RFC 6761 reserves for that interface, so a
//! client that resolves the name reaches this very socket. The socket's own bare `host:port`
//! ([`GallerySocket::address`]) is served beside it, for a client that dialled the address
//! rather than resolving the name.
//!
//! The encryption is negotiated IN BAND ([`::service_common::in_band_tls`]), so the one address
//! serves both a client dialling `https://` and a request made in the clear, and this service
//! never touches a key or a certificate. Which of the two a connection used is what the `401`
//! challenge's realm is spelled under, so a client fetches its token over the scheme it is
//! already talking on.
//!
//! WHAT ANSWERS is [`super::gallery_plane`], called directly rather than through the emulator's
//! router: this socket is the gallery's own address, the API served on it is not a modelled
//! operation of any service, and the `/v2` path space is NOT this gallery's alone — the PRIVATE
//! registry publishes its own `/v2` plane, and a request for `GET /v2/` carries nothing that
//! says which of the two registries it addresses. The ADDRESS is what says it, so the address
//! answers it.
//!
//! The socket's life is the store's: the handle is held on the service state, so the address
//! stays open for as long as a repository can be read, and dropping the store closes it and
//! severs every connection in flight. ONE socket serves the whole registry, because a request
//! names the repository by its PATH; it is opened by the first call that PUBLISHES an address
//! — a registry or repository read — and it is never re-opened, so a URI a client is holding
//! keeps naming the address that serves it.
//!
//! That is why a REPORTING operation may open one. A public registry is not a resource a caller
//! creates — this account owns exactly one, which `DescribeRegistries` answers for — so its
//! ADDRESS is owed to whoever asks about it, at the same instant, whether or not anybody had
//! called; what opening it materialises is this emulator's own serving address rather than
//! anything of the registry's contents. No repository record is touched and the address a later
//! caller reads is the same address.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ::bytes::Bytes;
use ::emulator_server::{listener_caps, BrowserVerdict, ListenerConn, RemoteOrigins, TlsUpgrader};
use ::http_body_util::{BodyExt as _, Full, Limited};
use ::tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The SigV4 signing name of this service, under which the socket's address is recorded as a
/// published data plane ([`::service_common::published_data_planes`]) — so an address this
/// service opened for its own registry API resolves to this service rather than to whatever else
/// reads a path on a host that names no service.
const SIGNING_NAME: &str = "ecr-public";

/// The address this gallery's registry API is served at, and the handle that keeps it open.
pub struct GallerySocket {
    /// The `host:port` the core reports this socket as dialable at — the transport the registry
    /// API is served over, and the address the NAME it is published under is written over. Served
    /// beside that name, for a client that dialled the socket rather than resolving it.
    address: String,
    /// This gallery's own universal prefix over that address
    /// ([`super::registry_address::gallery_authority_served_at`]) — the authority every
    /// `registryUri` and `repositoryUri` this service publishes leads with: a client that
    /// resolves it reaches this socket at it, and a reference written on it resolves in this
    /// gallery.
    authority: String,
    /// The socket itself. Never read: it is held because dropping it closes the port.
    _listener: ::emulator_server::ResourceListener,
}

/// Written by hand rather than derived: a core `ResourceListener` is not `Debug`. The socket is
/// reported by the address it answers on, which is what a reader needs.
impl std::fmt::Debug for GallerySocket {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GallerySocket")
            .field("address", &self.address)
            .field("authority", &self.authority)
            .finish()
    }
}

impl GallerySocket {
    /// The AUTHORITY this gallery is PUBLISHED at: its own universal prefix over the address
    /// below, which is what a client reads the registry's identity out of and dials.
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// The `host:port` the core bound this socket on, served beside the published name for a
    /// client that dialled the address rather than resolving the name.
    pub fn address(&self) -> &str {
        &self.address
    }
}

/// The AUTHORITY every URI this registry publishes is built on: this gallery's own universal
/// prefix over the `host:port` of the socket this emulator serves the gallery's registry API on,
/// opened on first use.
///
/// A published authority is read for TWO purposes — a client reads the labels that say which
/// kind of registry it is talking to, and it dials what they stand over — so it is those labels
/// over the address that API is answered at. The socket is opened by the first call that
/// publishes an address and kept for as long as the store lives, so every later read of the
/// registry or of a repository reports the same value and a client may keep a URI it was handed.
///
/// An emulator whose engine vends no listener at all has no socket of its own to publish, and
/// then the labels are written over the endpoint the CALLER reached this emulator on
/// ([`super::registry_address::published_gallery_authority`]): that is the one address such a
/// caller is known to reach, and the gallery's own routes are served there too for the paths
/// that name this registry unambiguously (`crate::service::registry_v2`).
///
/// The store guard is taken and released around the bind rather than held across it, because a
/// lock held across an await would make this future non-`Send`.
pub async fn published_gallery_authority<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<crate::state::ComAmazonawsEcrpublicSpencerfrontendserviceState>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    if let Some(open) = ensure_gallery_socket(engine, state, ctx.callback()).await {
        return open;
    }
    crate::state::registry_address::published_gallery_authority(ctx)
}

/// The authority of the socket this emulator serves the gallery's registry API on, opening it on
/// first use, or `None` when this engine vends no listener at all.
///
/// Opening the address changes no repository and is idempotent: the first socket is kept, so
/// every URI of every repository is published at one address for as long as the store lives.
pub async fn ensure_gallery_socket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<crate::state::ComAmazonawsEcrpublicSpencerfrontendserviceState>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) -> Option<String> {
    let _ = callback;
    {
        let store = state.lock();
        if let Some(open) = store.gallery_socket.as_ref() {
            return Some(open.authority().to_string());
        }
    }
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let handler = GalleryFrontDoor {
        state: state.clone(),
        // The core's own TLS server, lent to this plaintext socket so the `https://` half of the
        // address is terminated by the core rather than here. An emulator that could prepare
        // none serves the request made in the clear alone.
        upgrader: listeners.tls_upgrader().ok(),
    };
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one built
    // with no IO driver, which is what a host driving this emulator in process may hand a
    // request — leaves this call without an address of its own instead of taking the request
    // down with it.
    // Opened through the tree's ONE native-handler type
    // (`service_common::native_plane::open_tcp_plaintext`), so the connection-serving stack the
    // core builds around a handler is compiled once for the whole workspace.
    let opened = ::tokio::spawn(async move {
        ::service_common::native_plane::open_tcp_plaintext(&listeners, ::std::sync::Arc::new(handler))
            .await
            .ok()
    })
    .await;
    let listener = opened.ok().flatten()?;
    let address = ::service_common::data_plane_addressing::listener_authority(&listener);
    // This gallery's own documented prefix, written over that very address
    // ([`super::registry_address::gallery_authority_served_at`]) so the published value carries
    // the labels a client reads a public registry back from. It is served as it stands: this
    // socket answers a request addressed to it ([`addresses_the_published_gallery`]) and a
    // reference written on it resolves here, because the zone the labels stand over is the one a
    // resolver answers with the interface the core bound.
    let authority = crate::state::registry_address::gallery_authority_served_at(&address);

    let mut store = state.lock();
    // Another request may have opened one while this one was binding; keep the first, so a
    // published address never changes under a client. Dropping the loser closes its port.
    if let Some(open) = store.gallery_socket.as_ref() {
        return Some(open.authority().to_string());
    }
    if let Some(planes) = ::service_common::published_data_planes::PublishedPlanes::of(shared) {
        // Every spelling of this socket, so an in-process request addressing either of them
        // resolves to this service.
        planes.publish(&address, SIGNING_NAME);
        planes.publish(&authority, SIGNING_NAME);
    }
    store.gallery_socket = Some(GallerySocket {
        address,
        authority: authority.clone(),
        _listener: listener,
    });
    Some(authority)
}

/// Serves the published gallery address: every request it accepts is answered from this
/// service's own stored state ([`super::gallery_plane`]).
struct GalleryFrontDoor {
    /// The store the registry API is answered from — the same store the control plane writes, so
    /// a manifest a push persisted is the manifest a pull serves.
    state: ::engine::ServiceState<crate::state::ComAmazonawsEcrpublicSpencerfrontendserviceState>,
    upgrader: Option<TlsUpgrader>,
}

impl ::emulator_server::NativeHandler for GalleryFrontDoor {
    /// One call per accepted connection. The handles are cloned into the connection's own
    /// future, which is what the core's `'static` handler contract asks for.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let state = self.state.clone();
        let upgrader = self.upgrader.clone();
        Box::pin(serve_connection(state, upgrader, conn))
    }
}

/// Speak HTTP/1.1 on one accepted connection until the client closes it, answering each request
/// from this gallery's data plane.
///
/// HTTP/1.1 only, as a container client's registry requests speak: every request is fully
/// buffered, so nothing relies on HTTP/2 streaming. The header-read deadline and the body
/// ceiling are the core's, so a client that dribbles a request line, or sends more than one
/// connection may carry, cannot hold the connection permit the core issued for it.
async fn serve_connection(
    state: ::engine::ServiceState<crate::state::ComAmazonawsEcrpublicSpencerfrontendserviceState>,
    upgrader: Option<TlsUpgrader>,
    conn: ListenerConn,
) {
    // Which scheme the connection was negotiated under is what the `401` challenge names its
    // realm with, so a client fetches its token over the scheme it already reached this address
    // on.
    let Some((conn, encrypted)) = ::service_common::in_band_tls::negotiated_scheme(conn, upgrader)
        .await
    else {
        return;
    };
    let io = ::hyper_util::rt::TokioIo::new(conn);
    let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
        let state = state.clone();
        async move {
            // A panic anywhere behind this address is CONTAINED here and answered as the
            // protocol-shaped internal failure, exactly as the endpoint a control call arrives
            // on answers the same request: one client cannot take the connection, the listener
            // or the process down with it.
            let facts = ::emulator_server::RequestFacts::from_request(&request);
            Ok::<_, ::std::convert::Infallible>(
                ::emulator_server::contain_panics(facts, answer(state, request, encrypted)).await,
            )
        }
    });
    if let Err(error) = ::hyper::server::conn::http1::Builder::new()
        .timer(::hyper_util::rt::TokioTimer::new())
        .header_read_timeout(request_deadline())
        // The encoder's TITLE-CASE option, for the reason the published logo address sets it
        // ([`super::logo_socket`]): a registry client reads a response's field names AS
        // RECEIVED, and what it looks for is the canonical, hyphen-separated spelling each field
        // is specified under — `Docker-Content-Digest` beside a manifest, `Location` and
        // `Docker-Upload-UUID` on an open upload session, `Www-Authenticate` on the challenge.
        // Without it the same encoder writes the normalised lower-case name, which leaves such a
        // client unable to find the field at all.
        .title_case_headers(true)
        .serve_connection(io, service)
        .await
    {
        // A connection the client dropped, or a request this emulator could not frame, ends here
        // and takes nothing else with it: the next connection is served normally.
        ::tracing::debug!(%error, "a connection to the published gallery address ended before its response");
    }
}

/// How many registry request BODIES this address reads at once: the core's own HTTP in-flight
/// cap, one permit per request, taken before a byte of a body is read and released when the
/// answer is written.
fn in_flight() -> Arc<Semaphore> {
    static IN_FLIGHT: OnceLock<Arc<Semaphore>> = OnceLock::new();
    Arc::clone(IN_FLIGHT.get_or_init(|| Arc::new(Semaphore::new(listener_caps::MAX_HTTP_INFLIGHT))))
}

/// How long one request on this address may take, from its first field byte to the answer: the
/// core's own HTTP request deadline.
fn request_deadline() -> Duration {
    Duration::from_secs(listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// How many bytes of one request this address reads: the core's per-connection ceiling.
fn body_ceiling() -> usize {
    usize::try_from(listener_caps::MAX_BYTES_PER_CONN).unwrap_or(usize::MAX)
}

/// Answer one request to the published gallery address.
async fn answer(
    state: ::engine::ServiceState<crate::state::ComAmazonawsEcrpublicSpencerfrontendserviceState>,
    request: ::http::Request<::hyper::body::Incoming>,
    encrypted: bool,
) -> ::http::Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    if let Some(refused) = refused_before_dispatch(&parts) {
        return refused;
    }
    // One permit per request IN FLIGHT, taken BEFORE a byte of the body is read: what the bodies
    // being read hold at once is then the in-flight cap times the ceiling below, rather than the
    // connection cap times it.
    let Ok(permit) = in_flight().try_acquire_owned() else {
        return plain(503, SERVER_BUSY);
    };
    let limited = Limited::new(body, body_ceiling());
    let served = ::tokio::time::timeout(request_deadline(), async move {
        // Held for the whole read and the answer, and released with it.
        let _permit: OwnedSemaphorePermit = permit;
        let Ok(collected) = limited.collect().await else {
            return plain(413, BODY_TOO_LARGE);
        };
        let body = collected.to_bytes();
        let answered = super::gallery_plane::answer(&state, &parts, &body, encrypted);
        let (parts, body) = answered.into_parts();
        ::http::Response::from_parts(parts, Full::new(Bytes::from(body)))
    })
    .await;
    served.unwrap_or_else(|_| plain(504, REQUEST_TIMED_OUT))
}

/// The refusals this address decides itself, before any request is answered: the
/// transport-safety checks the core applies to its OWN HTTP listeners, taken from the core's own
/// predicates so this address and a core listener decide them alike, and the plane this socket
/// is the address OF. `None` lets the request through to the plane.
fn refused_before_dispatch(
    parts: &::http::request::Parts,
) -> Option<::http::Response<Full<Bytes>>> {
    let sent = |name: &str| parts.headers.get(name).and_then(|value| value.to_str().ok());

    // HTTP/1.1 requires a `Host`, and without an authority the rebinding guard cannot be run at
    // all, so a request carrying none is refused rather than served: this fails CLOSED, exactly
    // as the core's own HTTP listener does.
    let Some(host) = sent("host").or_else(|| parts.uri.host()) else {
        return Some(plain(421, HOST_REQUIRED));
    };
    // The hosts this address answers for: an ADDRESS of the interface this emulator's listeners
    // are bound on, which is the interface this socket itself is bound on, and the NAME this
    // gallery is published at — its own universal prefix over a zone that resolves to that same
    // interface ([`addresses_the_published_gallery`]), which is what a client holding a
    // `repositoryUri` dials. Any other host is one somebody else's resolver decides, which is
    // what the rebinding guard refuses.
    if !::service_common::data_plane_addressing::host_names_the_bound_interface(host)
        && !addresses_the_published_gallery(host)
    {
        return Some(plain(421, HOST_NOT_ALLOWED));
    }
    if ::emulator_server::is_websocket_upgrade(
        sent("connection"),
        sent("upgrade"),
        sent(":protocol"),
    ) {
        return Some(plain(501, NO_WEBSOCKETS));
    }
    if let BrowserVerdict::Forbid(reason) = ::emulator_server::classify_browser_request(
        sent("origin"),
        sent("sec-fetch-site"),
        // This address is the emulator's own, reached from the machine it runs on: the same
        // default a core HTTP listener carries, which admits no remote origin.
        &RemoteOrigins::SameOriginOnly,
        false,
    ) {
        return Some(plain(403, reason));
    }
    // A target that resolves out of the path space this plane is served under names another path
    // entirely, and that path is the only thing that says which image must answer.
    let path = parts.uri.path();
    if ::service_common::data_plane_addressing::carries_a_dot_segment(path) {
        return Some(plain(400, NOT_A_REQUEST));
    }
    // This socket is the address of ONE plane: the gallery's registry API. A request addressing
    // anything else is not served here at all — the control plane is reached at the emulator's
    // own endpoint.
    if !super::gallery_plane::addresses_the_gallery_api(path) {
        return Some(plain(404, NOT_THIS_PLANE));
    }
    None
}

/// Whether `host` is the NAME this gallery is published at: a public-registry authority
/// (`super::registry_address::names_the_public_gallery`) written over a zone that resolves to an
/// address this emulator answers on (`super::registry_address::names_this_emulator`, which
/// admits every name RFC 6761 reserves under the loopback zone and the interface a non-wildcard
/// bind names).
///
/// That is the form this gallery PUBLISHES ([`super::registry_address::gallery_authority_served_at`]),
/// beside the socket's own bare address ([`GallerySocket::address`]), for a client that resolves
/// it. A public-registry name over a zone somebody else's resolver decides — the one AWS serves
/// its own gallery in among them — is refused by the guard above, since nothing of this process
/// answers there.
fn addresses_the_published_gallery(host: &str) -> bool {
    crate::state::registry_address::names_the_public_gallery(host)
        && crate::state::registry_address::names_this_emulator(host)
}

/// One answer of this address's own, for a request the registry API never saw. Plain text rather
/// than a registry error document: these are transport refusals, decided before any registry
/// endpoint was addressed.
fn plain(status: u16, message: &str) -> ::http::Response<Full<Bytes>> {
    let body = Bytes::from(message.to_string());
    ::http::Response::builder()
        .status(status)
        .header("content-type", "text/plain; charset=utf-8")
        .header("content-length", body.len().to_string())
        .body(Full::new(body.clone()))
        // Every argument is this function's own, so the builder cannot fail; answer a bare
        // status rather than panicking if it ever does.
        .unwrap_or_else(|_| {
            let mut response = ::http::Response::new(Full::new(body));
            *response.status_mut() = ::http::StatusCode::INTERNAL_SERVER_ERROR;
            response
        })
}

/// What this address answers a request whose `Host` is not the address it serves.
const HOST_NOT_ALLOWED: &str = "This address does not serve that host.\n";

/// What it answers a request that names no host at all, which no HTTP/1.1 request may.
const HOST_REQUIRED: &str = "This address requires the host it is addressed by.\n";

/// What it answers a WebSocket upgrade, which this address does not serve.
const NO_WEBSOCKETS: &str = "This address does not serve WebSocket connections.\n";

/// What it answers a request carrying more than one connection may.
const BODY_TOO_LARGE: &str = "This request is larger than this address accepts.\n";

/// What it answers a request that did not finish within one request deadline.
const REQUEST_TIMED_OUT: &str = "This request took longer than this address allows.\n";

/// What it answers a request that arrived while this address was already reading as many bodies
/// as it reads at once.
const SERVER_BUSY: &str = "This address is serving as many requests as it can. Try again.\n";

/// What it answers a request it could not read as one at all.
const NOT_A_REQUEST: &str = "This request could not be read.\n";

/// What it answers a request addressing something other than this gallery's registry API.
const NOT_THIS_PLANE: &str = "This address serves the registry API of this public gallery.\n";
