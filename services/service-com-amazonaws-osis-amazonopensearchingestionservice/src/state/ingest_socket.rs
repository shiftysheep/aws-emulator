// SPDX-License-Identifier: CC0-1.0

//! The SOCKET one pipeline's ingestion endpoint is also served on: a port of this emulator's
//! own that answers that pipeline's source paths, and the handover of what arrives there to
//! this emulator's own front door.
//!
//! `Pipeline$IngestEndpointUrls` is "the ingestion endpoints for the pipeline, which you can
//! send data to": a client takes the entry, appends the path its own Data Prepper `http`
//! source declares and POSTs its records there. What the entry carries is the HOST this
//! service's own form gives the pipeline, on the port this emulator answers on
//! ([`super::ingest_endpoint`]) — the value NAMES the pipeline, which is what a client reads
//! the pipeline, the Region and one endpoint apart from another's by, and a bare interface
//! literal carries none of that.
//!
//! Beside it a pipeline gets a SOCKET of its own, opened through the core
//! (`engine.listeners().http(..)`, which owns the socket, the bind interface, the port range
//! and the TLS): ONE socket per pipeline, so the PORT alone says which pipeline a request that
//! arrives there is for, leaving the whole path to the pipeline's own source. It is served and
//! published in no modelled member ([`super::ingest_endpoint`]), exactly as the path-style
//! addressing of the same endpoint is — and it is no address the published host could be served
//! at either, since a resource listener of the core admits only a `Host` that names the
//! interface it is bound on.
//!
//! The socket is the ADDRESS, not the data plane: everything a request it accepts is answered
//! BY — which pipeline it reached, the source paths that pipeline's configuration declares,
//! the sinks the records are written to — stays in [`crate::service::ingest_plane`], which
//! serves the same request however it was addressed. What the socket owns is the TRANSPORT: it
//! hands each request it accepts to this emulator's own front door over the in-process callback
//! ([`forwarded`]), BYTE FOR BYTE — the `Authorization` field among them — so the credential an
//! ingest request carries is verified by the one authenticator the router verifies every other
//! request of this emulator with, and an unsigned POST is refused there exactly as an unsigned
//! control-plane call is.
//!
//! Where it hands the request is fixed and is THIS PROCESS: the in-process callback
//! (`smithy_server_runtime::EmbeddedEmulator::http_connector`) dispatches it back into the very
//! router this pipeline was created through, which opens no connection and reaches no address
//! outside this emulator. Nothing a caller sends chooses that destination — there is no target
//! to configure — and the host the request carries is only read, as an address the pipeline's
//! own record holds.
//!
//! What it hands over is a request to THIS endpoint: this port carries one pipeline's ingestion
//! endpoint, and the port is what says which pipeline that is, so a request that reached it
//! while addressing another address of this machine is answered here
//! ([`serves_this_endpoint`]) rather than handed to a front door that routes by the address a
//! request STATES. So are the two path spaces this emulator reaches at its OWN endpoint — this
//! service's modelled routes and the reserved data-plane namespace ([`serves`]) — leaving this
//! port serving the pipeline's own source paths and nothing else.
//!
//! The socket's life is the pipeline's: the handle is held on this service's own store under
//! the pipeline's name
//! ([`super::ComAmazonawsOsisAmazonopensearchingestionserviceState::ingest_sockets`]), so the
//! records that say which pipelines exist and the ports those pipelines answer on are read
//! under ONE lock and cannot drift apart. Dropping it — which the delete does — closes the port
//! and severs what is in flight on it, so a pipeline that is gone answers at that address no
//! longer. How many ports one store can hold open is bounded by the resources a caller may
//! create: one per pipeline, and a store holds at most [`super::MAX_PIPELINES`] of those.
//!
//! An emulator that can open NO socket at all (an engine that vends no listeners, a host
//! driving this emulator on a runtime with no IO, a port range or a descriptor table with no
//! room left — the last two reported as a warning naming the bind that failed) leaves the
//! pipeline with no socket of its own, and nothing of what it PUBLISHES changes: the endpoint
//! is the pipeline-named host on this emulator's own endpoint either way
//! ([`super::ingest_endpoint`]), which is also where its path-style addressing is served.

use std::future::Future;
use std::pin::Pin;

use ::aws_smithy_runtime_api::client::http::HttpConnector as _;
use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

/// The scheme the socket speaks: the core terminates TLS on every listener it opens, and the
/// records a client sends to an ingestion endpoint travel over it.
const SOCKET_SCHEME: &str = "https";

/// What this socket answers a request its own machinery could not hand over: the status a
/// proxy answers when it produced the answer itself rather than the plane behind the address.
const NOT_SERVED_STATUS: u16 = 502;

/// The media type the answer above carries.
const PLAIN_TEXT: &str = "text/plain; charset=utf-8";

/// The sentence that answer carries. The front door is this same process, so this is never an
/// answer about the records: it says the address could not serve the request at all.
const NOT_SERVED: &str = "This ingestion endpoint could not serve the request.";

/// What it answers a request addressing something other than this endpoint's own surface, and
/// the sentence it carries: this port serves ONE pipeline's ingestion endpoint, so the paths it
/// takes are that pipeline's own source paths and nothing else.
const NOT_AN_ENDPOINT_PATH_STATUS: u16 = 404;
const NOT_AN_ENDPOINT_PATH: &str =
    "This ingestion endpoint serves the pipeline's own source paths only.";

/// What it answers a request that reached this port while ADDRESSING another address of this
/// machine, and the sentence it carries: the status a server answers for a request directed at
/// an authority it does not serve.
const MISDIRECTED_STATUS: u16 = 421;
const MISDIRECTED: &str = "This address serves one pipeline's ingestion endpoint only.";

/// The fields of the client's own request this leg does not pass on: the framing of the
/// connection the client opened, which belongs to that connection and not to the request the
/// front door is handed.
///
/// Everything else travels verbatim, the `Authorization` field included, because the front door
/// is what VERIFIES it (see the module docs) and because a signature is computed over the
/// fields the client signed — dropping one it signed would make every signed POST unverifiable.
/// The length of the body is kept for the same reason: this leg carries the very same bytes, so
/// the field still describes them.
const HEADERS_NOT_FORWARDED: &[::http::HeaderName] = &[
    ::http::header::CONNECTION,
    ::http::header::TRANSFER_ENCODING,
    ::http::header::UPGRADE,
];

/// One pipeline's ingestion-endpoint socket: the `host:port` it answers at, and the handle that
/// keeps that port open.
pub struct IngestSocket {
    /// The address this pipeline's ingestion endpoint is also served at, which the pipeline's
    /// own record keeps ([`super::StoredPipeline::ingest_socket_authority`]) so the plane
    /// serves what arrives there.
    authority: String,
    /// Held only to keep the port open; the core owns the socket and its TLS. Dropping it
    /// closes the port and severs what is in flight.
    _listener: ::emulator_server::ResourceListener,
}

impl IngestSocket {
    /// The `host:port` this pipeline's ingestion endpoint is served at.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }
}

/// Written by hand rather than derived: an [`IngestSocket`] holds a core `ResourceListener`,
/// which is a live socket and carries no `Debug`. What is diagnosable is the address it
/// answers at.
impl std::fmt::Debug for IngestSocket {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IngestSocket")
            .field("authority", &self.authority)
            .finish()
    }
}

/// Open the socket one pipeline's ingestion endpoint is also served on, or `None` where this
/// emulator can open none — an engine that vends no listeners, no runtime to bind a socket on,
/// and a bind that could not be made at all. Each of those leaves the pipeline served at the
/// endpoint it publishes (see the module docs) rather than taking the create down with it.
///
/// `reached` is the address the create's own caller reached this emulator at, which is the one
/// of this machine's addresses to publish when the core bound every one of them.
pub async fn open_ingest_socket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: EmbeddedEmulator,
    reached: Option<&str>,
) -> Option<IngestSocket> {
    let listeners = shared_engine(engine)?.listeners();
    // The address this socket answers at, which the core assigns as it binds: the handler reads
    // it to tell a request addressed to THIS endpoint from one addressed to another address of
    // this machine ([`serves_this_endpoint`]), and it is therefore shared with the handler
    // rather than passed to it.
    let served_at: ::std::sync::Arc<::std::sync::OnceLock<String>> =
        ::std::sync::Arc::new(::std::sync::OnceLock::new());
    let handler = IngestEndpointSocket {
        callback,
        served_at: ::std::sync::Arc::clone(&served_at),
    };
    // The runtime is asked for rather than assumed, and the bind runs on a task of its OWN: a
    // host driving this emulator in process may poll a request on another executor, or on a
    // runtime built with no IO driver, and neither can open a socket.
    let runtime = ::tokio::runtime::Handle::try_current().ok()?;
    let opened = runtime
        .spawn(async move {
            listeners
                .http(handler, ::emulator_server::HttpPolicy::default())
                .await
        })
        .await;
    let listener = match opened {
        Ok(Ok(listener)) => listener,
        // Reported rather than discarded, so a port range or a descriptor table that is
        // exhausted is told apart from a runtime that opens no sockets at all.
        Ok(Err(error)) => {
            ::tracing::warn!(
                %error,
                "a pipeline's ingestion-endpoint socket could not be opened"
            );
            return None;
        }
        Err(_cancelled) => return None,
    };
    let authority =
        ::service_common::data_plane_addressing::published_listener_authority_reached_at(
            &listener, reached,
        );
    // The address the handler holds this endpoint to, published to it before this function
    // returns that address: nothing can have dialled it yet, because the address is published
    // by the create this returns to.
    let _ = served_at.set(authority.clone());
    Some(IngestSocket {
        authority,
        _listener: listener,
    })
}

/// The shared engine behind a handler's `Eng`, which is what vends the core's listeners.
fn shared_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<&::engine::InMemoryEngine> {
    (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()
}

/// Serves ONE pipeline's own address: it hands every request the core accepts there to
/// this emulator's own front door, which verifies the credential it carries and routes it to
/// the ingest plane (see the module docs).
struct IngestEndpointSocket {
    /// The handle onto the emulator this socket belongs to — the one the create that opened it
    /// was serving — so the request is answered by the very router the control plane is served
    /// by, out of the same records.
    callback: EmbeddedEmulator,
    /// The address this socket answers at — the one the pipeline's record holds — which is
    /// what a request reaching it has to address ([`serves_this_endpoint`]). Shared with the
    /// open above because the core assigns the port as it binds, which is after this handler is
    /// built.
    served_at: ::std::sync::Arc<::std::sync::OnceLock<String>>,
}

impl ::emulator_server::HttpHandler for IngestEndpointSocket {
    fn handle(
        &self,
        req: ::http::Request<Vec<u8>>,
    ) -> Pin<Box<dyn Future<Output = ::http::Response<Vec<u8>>> + Send>> {
        let callback = self.callback.clone();
        let served_at = self.served_at.get().cloned();
        Box::pin(async move { forwarded(&callback, served_at.as_deref(), req).await })
    }
}

/// Hand one request this socket accepted to the front door, and answer with what the front
/// door answered.
///
/// The request travels as the client sent it — the same method, the same path and query, the
/// same body, and the same fields but the connection's own framing — so the signature the
/// client computed over it is the signature the router verifies, and the host it addressed is
/// the one the pipeline's record holds.
async fn forwarded(
    callback: &EmbeddedEmulator,
    served_at: Option<&str>,
    req: ::http::Request<Vec<u8>>,
) -> ::http::Response<Vec<u8>> {
    // This port carries ONE pipeline's ingestion endpoint — so a request that reached it while
    // addressing another address of this machine is answered here rather than handed to a front
    // door that routes by the address a request STATES.
    if !serves_this_endpoint(&req, served_at) {
        return worded(MISDIRECTED_STATUS, MISDIRECTED);
    }
    // And this endpoint serves the pipeline's own source paths: the control-plane route space
    // and the reserved data-plane namespace are reached at the emulator's own endpoint, not at
    // a pipeline's.
    if !serves(req.uri().path()) {
        return worded(NOT_AN_ENDPOINT_PATH_STATUS, NOT_AN_ENDPOINT_PATH);
    }
    let Some(request) = handed_over(req) else {
        return not_served();
    };
    match callback.http_connector().call(request).await {
        Ok(answer) => {
            let mut answered = ::http::Response::builder().status(answer.status().as_u16());
            for (name, value) in answer.headers().iter() {
                answered = answered.header(name, value);
            }
            let body = answer
                .into_body()
                .bytes()
                .map(<[u8]>::to_vec)
                .unwrap_or_default();
            answered
                .body(body.clone())
                .unwrap_or_else(|_| ::http::Response::new(body))
        }
        // The router is this same process, so this is no answer about the records: it is
        // reported as an answer this address could not produce.
        Err(_undelivered) => not_served(),
    }
}

/// Whether `req` addresses THIS endpoint: the address it states is the one this socket answers
/// at — the same PORT, which is this endpoint's identity since this emulator opens one socket per
/// pipeline, and the same HOST, by the name it was published under or by another spelling of the
/// loopback interface the core binds (`emulator_server::is_loopback_host`, the core's own reading
/// of that question).
///
/// So a request that reached this port while addressing another address of this emulator — its
/// front door, another pipeline's endpoint, a name of an operator's own this socket was not
/// published under — addresses this endpoint not at all, and is never handed to a front door that
/// would resolve the address the request STATES rather than the one it reached.
///
/// It fails CLOSED where this socket does not know its own address yet, and for a request stating
/// no address at all: HTTP/1.1 requires one, and without it there is nothing to hold to this port.
fn serves_this_endpoint(req: &::http::Request<Vec<u8>>, served_at: Option<&str>) -> bool {
    use ::service_common::data_plane_addressing::{addressed_port, host_only};

    let Some(served_at) = served_at else {
        return false;
    };
    let Some(stated) = req
        .headers()
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| req.uri().host())
    else {
        return false;
    };
    let stated_port = addressed_port(Some(stated));
    if stated_port.is_none() || stated_port != addressed_port(Some(served_at)) {
        return false;
    }
    let stated_host = host_only(stated).trim_end_matches('.');
    let served_host = host_only(served_at);
    stated_host.eq_ignore_ascii_case(served_host)
        || (::emulator_server::is_loopback_host(stated_host)
            && ::emulator_server::is_loopback_host(served_host))
}

/// Whether `path` is one this endpoint serves at all: a path within the pipeline's own ingestion
/// endpoint, which is every path but the two this emulator reaches at its OWN endpoint — the
/// segments this service's modelled routes are rooted at ([`crate::ROUTE_PATH_SEGMENTS`]) and the
/// reserved data-plane namespace
/// (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`).
fn serves(path: &str) -> bool {
    match ::service_common::data_plane_addressing::first_segment(path) {
        Some((first, _)) => {
            first != ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
                && !crate::ROUTE_PATH_SEGMENTS.contains(&first)
        }
        // A target that is not an absolute path is no path within this endpoint either.
        None => false,
    }
}

/// The request the front door is handed, or `None` for one that names no host at all — which
/// addresses no pipeline, since the address is what names one.
fn handed_over(req: ::http::Request<Vec<u8>>) -> Option<RtRequest> {
    let (parts, body) = req.into_parts();
    // The host the client ADDRESSED, which is both an address a pipeline's record holds
    // and the host its signature was computed over.
    let authority = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| parts.uri.host())?;
    let path_and_query = parts
        .uri
        .path_and_query()
        .map_or_else(|| "/".to_string(), ::std::string::ToString::to_string);
    let mut builder = ::http::Request::builder()
        .method(parts.method.clone())
        .uri(format!("{SOCKET_SCHEME}://{authority}{path_and_query}"));
    for (name, value) in parts.headers.iter() {
        if HEADERS_NOT_FORWARDED.contains(name) {
            continue;
        }
        builder = builder.header(name, value);
    }
    RtRequest::try_from(builder.body(SdkBody::from(body)).ok()?).ok()
}

/// The answer this socket words itself for a request it could not hand over.
fn not_served() -> ::http::Response<Vec<u8>> {
    worded(NOT_SERVED_STATUS, NOT_SERVED)
}

/// One answer this socket words itself: a status and the sentence that says why.
fn worded(status: u16, reason: &'static str) -> ::http::Response<Vec<u8>> {
    ::http::Response::builder()
        .status(status)
        .header(::http::header::CONTENT_TYPE, PLAIN_TEXT)
        .body(reason.as_bytes().to_vec())
        .unwrap_or_else(|_| ::http::Response::new(reason.as_bytes().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request as a client sends it to a pipeline's published address.
    fn request(host: Option<&str>, uri: &str) -> ::http::Request<Vec<u8>> {
        let mut builder = ::http::Request::builder().method("POST").uri(uri);
        if let Some(host) = host {
            builder = builder.header(::http::header::HOST, host);
        }
        builder
            .header(::http::header::AUTHORIZATION, "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/eu-west-2/osis/aws4_request, SignedHeaders=host, Signature=abc")
            .header(::http::header::CONNECTION, "keep-alive")
            .body(b"[{\"marker\":\"one\"}]".to_vec())
            .expect("a well-formed request")
    }

    /// RULE: the request handed to the front door is the one the client sent — same method,
    /// same path and query, same body and same fields, over the host it addressed — minus the
    /// framing of the connection it arrived on, so the signature it carries still verifies.
    #[test]
    fn the_request_is_handed_over_as_the_client_sent_it() {
        // The rows span what the rule generalises over: the address the client dialled (a
        // loopback literal with a port, a bracketed IPv6 one, a loopback name) and the target
        // it asked for (a source path, a deeper one, one carrying a query, the root).
        let rows: &[(&str, &str, &str, &str)] = &[
            ("a source path", "127.0.0.1:41657", "/ingest", "/ingest"),
            (
                "a deeper source path",
                "127.0.0.1:41657",
                "/log/orders/ingest",
                "/log/orders/ingest",
            ),
            (
                "a path carrying a query",
                "[::1]:9297",
                "/ingest?batch=1",
                "/ingest?batch=1",
            ),
            ("the root of the endpoint", "localhost:9297", "/", "/"),
        ];
        for (case, host, uri, expected_target) in rows {
            let handed = handed_over(request(Some(host), uri))
                .unwrap_or_else(|| panic!("case {case:?}: the request must be handed over"));
            let expected_uri = format!("https://{host}{expected_target}");
            assert_eq!(
                handed.uri(),
                expected_uri,
                "case {case:?}: expected the front door to be handed {expected_uri:?}, got {:?}",
                handed.uri()
            );
            assert_eq!(
                handed.method(),
                "POST",
                "case {case:?}: expected the client's own method, got {:?}",
                handed.method()
            );
            assert_eq!(
                handed.headers().get(::http::header::HOST.as_str()),
                Some(*host),
                "case {case:?}: expected the host the client addressed, got {:?}",
                handed.headers().get(::http::header::HOST.as_str())
            );
            assert!(
                handed
                    .headers()
                    .get(::http::header::AUTHORIZATION.as_str())
                    .is_some_and(|presented| presented.contains("AWS4-HMAC-SHA256")),
                "case {case:?}: the credential the client presented must travel to the front \
                 door, got {:?}",
                handed.headers().get(::http::header::AUTHORIZATION.as_str())
            );
            assert_eq!(
                handed
                    .headers()
                    .get(::http::header::CONNECTION.as_str()),
                None,
                "case {case:?}: the connection's own framing is not handed over, got {:?}",
                handed.headers().get(::http::header::CONNECTION.as_str())
            );
            let body = handed.body().bytes().unwrap_or_default();
            assert_eq!(
                body,
                b"[{\"marker\":\"one\"}]",
                "case {case:?}: expected the records the client posted, got {:?}",
                String::from_utf8_lossy(body)
            );
        }
    }

    /// RULE: a request naming no host at all addresses no pipeline, and is not handed over.
    #[test]
    fn a_request_naming_no_host_addresses_no_pipeline() {
        let handed = handed_over(request(None, "/ingest"));
        assert!(
            handed.is_none(),
            "case \"no host at all\": expected no request to hand over, got {:?}",
            handed.map(|request| request.uri().to_string())
        );
    }

    /// RULE: a pipeline's own port serves that pipeline's source paths and nothing else — the
    /// paths this emulator reaches at its OWN endpoint are not served at a pipeline's address.
    #[test]
    fn a_pipelines_port_serves_its_own_source_paths_only() {
        // (case, the path a request asked for, whether this endpoint serves it)
        let rows: &[(&str, &str, bool)] = &[
            ("the source path a configuration declares", "/ingest", true),
            ("the documented default source path", "/log/ingest", true),
            ("the root of the endpoint", "/", true),
            (
                "a control-plane route of this service",
                "/2022-01-01/osis/deletePipeline/orders",
                false,
            ),
            (
                "the reserved data-plane namespace",
                "/_aws/osis/orders/ingest",
                false,
            ),
            ("a target that is no absolute path", "ingest", false),
        ];
        for (case, path, expected) in rows {
            let served = serves(path);
            assert_eq!(
                served, *expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {served:?}"
            );
        }
    }

    /// RULE: a request reaching this port serves THIS endpoint only where the address it states
    /// is the one this socket answers at — the same port, and the same host by its published
    /// name or another spelling of the loopback interface.
    #[test]
    fn a_request_addressing_another_address_is_not_this_endpoints() {
        let served_at = "127.0.0.1:41657";
        // (case, the address the request stated, whether this endpoint serves it)
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("this endpoint's own address", Some("127.0.0.1:41657"), true),
            (
                "its port on another spelling of the loopback interface",
                Some("localhost:41657"),
                true,
            ),
            ("its port on the IPv6 loopback", Some("[::1]:41657"), true),
            ("the emulator's own front door", Some("127.0.0.1:9297"), false),
            ("another pipeline's endpoint", Some("127.0.0.1:44403"), false),
            (
                "a name of an operator's own on this port",
                Some("emulator.internal:41657"),
                false,
            ),
            ("an address naming no port at all", Some("127.0.0.1"), false),
            ("no address at all", None, false),
        ];
        for (case, stated, expected) in rows {
            let serves = serves_this_endpoint(&request(*stated, "/ingest"), Some(served_at));
            assert_eq!(
                serves, *expected,
                "case {case:?}: expected {expected:?} for {stated:?}, got {serves:?}"
            );
        }
        // A socket published under a name of an operator's own is addressed by that name.
        assert!(
            serves_this_endpoint(
                &request(Some("emulator.internal:41657"), "/ingest"),
                Some("emulator.internal:41657")
            ),
            "case \"a socket published under an operator's own name\": expected its own address \
             to address it"
        );
        // And a socket that does not know its own address yet serves nothing: it fails closed.
        assert!(
            !serves_this_endpoint(&request(Some("127.0.0.1:41657"), "/ingest"), None),
            "case \"a socket with no address of its own yet\": expected nothing to be served"
        );
    }
}
