// SPDX-License-Identifier: CC0-1.0

//! The servers THE MACHINE a program is running inside is listening with, as a connection that
//! program opens ITSELF reaches them.
//!
//! # The rule this module implements
//!
//! A program inside a machine reaches a server of THAT machine without a packet leaving it: the
//! address is the machine's own — its loopback interface, or the address of its own network
//! interface — so no route, no security group and nothing of the network between machines
//! decides the connection. What decides it is whether a server of the machine is listening on
//! the port: one that is accepts the connection and answers the request written on it, and a
//! port nothing of the machine listens on is refused, which is the one thing a host says for a
//! port of its own that is closed.
//!
//! It is the precondition every in-guest reachability probe is built on. A program starts a
//! server in one invocation and reads it back in the next, and the whole point of reading it
//! back over the machine's own loopback is to tell a server that is not there (a REFUSED
//! connection) from a network that did not carry the packets (no answer at all). A machine that
//! refuses its own listener leaves a client unable to tell the two apart, so nothing it then
//! concludes about the network holds.
//!
//! A connection to a port of ANOTHER machine of the same account is the same question asked of
//! one more decider: the network between the two machines, which either carries the packets to
//! that machine — where the port decides it exactly as above — or does not, in which case
//! nothing comes back at all and only the program's own wait ends the attempt. The component
//! that owns the machines is the one that knows both, so it answers the whole of it
//! ([`MachineReach`]) and the component running the program reports what it answered.
//!
//! # What is here
//!
//! The seam between the two halves of that, which sit in different crates: the component that
//! owns the MACHINE answers what is listening on it and what such a server serves
//! ([`MachineListeners`]), and the component that runs the PROGRAM opens the connection and
//! carries its bytes ([`carry_connection`]). One copy for every service that runs a program
//! inside a machine of this emulator, because what it implements is one rule.
//!
//! Nothing here opens a socket or reaches a host path: the connection is a pipe inside this
//! process, and the server's end of it is framed by the maintained HTTP server this workspace
//! already serves its in-process planes with.

use std::sync::Arc;

use ::bytes::Bytes;
use ::emulator_server::ListenerConn;
use ::http_body_util::Full;

// What such a server ANSWERED one request with is the answer shape this workspace already has
// for "a server a workload of this emulator is listening with", re-exported rather than copied
// so the two cannot drift.
pub use crate::served_http_addresses::AddressAnswer;

/// How much the pipe one such connection runs on buffers in each direction before the writer
/// waits for the reader: the buffer a connection to a data plane of this emulator runs on
/// ([`crate::dialable_data_planes`]), read from there rather than written twice — it bounds the
/// same thing for the same reason, so the two cannot drift.
pub const CONNECTION_BUFFER_BYTES: usize = crate::dialable_data_planes::CONNECTION_BUFFER_BYTES;

/// ONE request a program of the machine wrote on such a connection, as the server reads it.
///
/// The METHOD and the TARGET, which is what a static server of a machine answers out of
/// ([`crate::static_web_servers`]): a server whose answer depends on a HEADER or on a request
/// BODY — a metadata service that requires a token, a conditional request — is not one this seam
/// carries, and a caller serving one asks for the fields it needs here rather than answering a
/// bare request as though it had carried them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineHttpRequest {
    /// The method it asks with, as the program wrote it.
    pub method: String,
    /// The target it asks for: the path, with the query after it.
    pub path: String,
}

/// What a server of that machine ANSWERED one such request with: the status it answered, the
/// media type it declared and the bytes of the document it served
/// ([`crate::served_http_addresses::AddressAnswer`], the one answer shape of a workload's own
/// server).
pub type MachineHttpAnswer = AddressAnswer;

/// What a connection a program of a guest opens to `host`:`port` MEETS, as the component that
/// owns that program's machine answers it.
///
/// The three outcomes a client can tell apart from inside the machine, and they are a different
/// diagnosis each: a server answered, the machine answered that nothing is listening there, or
/// nothing answered at all. A program that cannot tell the last two apart cannot tell a closed
/// port from a filter that is dropping its packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineReach {
    /// A server is listening there, and everything between the program and it admitted the
    /// packets: the connection is accepted, and the request written on it is answered
    /// ([`MachineListeners::answered`]).
    Listening,
    /// The packets reached the machine and nothing is listening on that port, so the machine
    /// itself refuses the connection — the one thing a host says for a port that is closed.
    Refused,
    /// Something between the two DROPPED the packets — a filter that admits none of them, or a
    /// network that carries nothing toward that address — so no reply comes back at all and
    /// only the program's own wait ends the attempt.
    Dropped,
    /// Not an address this seam decides anything about, which leaves the attempt to whatever
    /// else the component running the program can reach.
    Elsewhere,
}

/// What the MACHINE a program runs inside is listening with, as the component that owns that
/// machine answers it.
///
/// Asked on every question rather than read once, so a program is answered out of what the
/// machine holds at the instant it asks: a server a command started is there for the next
/// connection, and one that was stopped is not.
pub trait MachineListeners: ::std::fmt::Debug + Send + Sync + 'static {
    /// Whether a server a connection to `host`:`port` reaches is listening there — `host` as the
    /// program wrote it.
    ///
    /// `false` for an address that is not one this seam decides about, and for one it decides
    /// nothing is listening at: the two are told apart by [`Self::reach`].
    fn listening(&self, host: &str, port: u16) -> bool;

    /// What a connection to `host`:`port` from the program's own machine MEETS
    /// ([`MachineReach`]).
    ///
    /// Defaults to the two outcomes [`Self::listening`] alone can state, so a component that
    /// answers only for the ports of the program's own machine keeps saying exactly what it said
    /// before: a server that is listening there, and otherwise an address this seam decides
    /// nothing about.
    fn reach(&self, host: &str, port: u16) -> MachineReach {
        if self.listening(host, port) {
            MachineReach::Listening
        } else {
            MachineReach::Elsewhere
        }
    }

    /// What the server listening at `host`:`port` answers `request` with, out of what the
    /// machine holds now.
    ///
    /// `None` is a server that produced no answer at all — a port nothing is listening on any
    /// more, or a server whose own run produced nothing — and the connection is then closed with
    /// no response written, which is a server that did not answer rather than an answer nothing
    /// produced.
    fn answered(
        &self,
        host: &str,
        port: u16,
        request: &MachineHttpRequest,
    ) -> Option<MachineHttpAnswer>;
}

/// Carry ONE connection a program opened to `host`:`port`: read the requests written on it and
/// answer each from the server `listeners` holds for that address.
///
/// The framing is the maintained HTTP server's ([`::hyper`]), the same one this workspace serves
/// its other in-process endpoints with, so a request the program wrote by hand is read exactly as
/// a server reads it and the answer carries the status, the media type and the length of what
/// that server served. A connection the program closes, and a request that is no request at all,
/// end the carrying: nothing else of the machine is affected by either.
pub async fn carry_connection(
    listeners: Arc<dyn MachineListeners>,
    host: String,
    port: u16,
    conn: ListenerConn,
) {
    let io = ::hyper_util::rt::TokioIo::new(conn);
    let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
        let listeners = Arc::clone(&listeners);
        let host = host.clone();
        async move {
            let asked = MachineHttpRequest {
                method: request.method().as_str().to_string(),
                path: request
                    .uri()
                    .path_and_query()
                    .map_or_else(|| request.uri().path().to_string(), ToString::to_string),
            };
            listeners
                .answered(&host, port, &asked)
                .map(|answered| written(&answered))
                .ok_or(NotAnswered)
        }
    });
    // HTTP/1.1 only, as a static server of a machine serves: every request is read in full, so
    // nothing relies on streaming, and a request that asked for no persistent connection is
    // answered and the connection closed — which is what lets a program reading until the end of
    // the stream see the end of one. A program that opens a connection and writes no request
    // holds it only until the core's own HTTP request deadline, which is as long as any other
    // endpoint of this emulator waits for one.
    let served = ::hyper::server::conn::http1::Builder::new()
        .timer(::hyper_util::rt::TokioTimer::new())
        .header_read_timeout(::std::time::Duration::from_secs(
            ::emulator_server::listener_caps::HTTP_REQUEST_DEADLINE_SECS,
        ))
        .serve_connection(io, service)
        .await;
    if let Err(error) = served {
        // A connection the program dropped, or bytes that framed no request at all: the
        // connection ends here and takes nothing else with it.
        ::tracing::debug!(%error, "a connection to a machine's own listener ended unanswered");
    }
}

/// What a server of the machine produced NO answer for, which closes the connection with nothing
/// written on it.
#[derive(Debug)]
struct NotAnswered;

impl ::std::fmt::Display for NotAnswered {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str("no server of this machine answered the request")
    }
}

impl ::std::error::Error for NotAnswered {}

/// The answer as it goes on the wire: the status the server set, the media type it declared and
/// the length of the document it served, which is what a client reads off the response.
fn written(answered: &MachineHttpAnswer) -> ::http::Response<Full<Bytes>> {
    let body = Bytes::from(answered.body.clone());
    let mut built = ::http::Response::builder()
        .status(answered.status)
        .header(::http::header::CONTENT_LENGTH, body.len().to_string());
    if let Some(content_type) = &answered.content_type {
        built = built.header(::http::header::CONTENT_TYPE, content_type);
    }
    built.body(Full::new(body)).unwrap_or_else(|_| {
        // A status or a media type that cannot be written as a response at all: nothing of this
        // answer reaches the client, so it is answered the status a server answers for an answer
        // it could not produce, carrying no document — a document under a status that was never
        // the server's would read as an answer that server served.
        ::tracing::warn!(
            status = answered.status,
            "a machine's own listener answered a status that cannot be written as a response"
        );
        let mut response = ::http::Response::new(Full::new(Bytes::new()));
        *response.status_mut() = ::http::StatusCode::INTERNAL_SERVER_ERROR;
        response
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::std::collections::BTreeMap;

    use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    /// A machine listening with one server per port, each answering one document.
    #[derive(Debug)]
    struct Listening(BTreeMap<u16, (&'static str, &'static str)>);

    impl MachineListeners for Listening {
        fn listening(&self, host: &str, port: u16) -> bool {
            host == "127.0.0.1" && self.0.contains_key(&port)
        }

        fn answered(
            &self,
            host: &str,
            port: u16,
            request: &MachineHttpRequest,
        ) -> Option<MachineHttpAnswer> {
            if !self.listening(host, port) {
                return None;
            }
            let (path, document) = self.0.get(&port)?;
            if request.path != *path {
                return Some(MachineHttpAnswer {
                    status: 404,
                    content_type: None,
                    body: Vec::new(),
                });
            }
            Some(MachineHttpAnswer {
                status: 200,
                content_type: Some("text/plain".to_string()),
                body: document.as_bytes().to_vec(),
            })
        }
    }

    /// Write `request` on a connection carried to the listeners and read back everything the
    /// server wrote, as a program of the machine reads it.
    async fn exchanged(listeners: Arc<dyn MachineListeners>, port: u16, request: &str) -> String {
        let (client, served) = ::tokio::io::duplex(CONNECTION_BUFFER_BYTES);
        let carrying = ::tokio::spawn(carry_connection(
            listeners,
            "127.0.0.1".to_string(),
            port,
            Box::new(served),
        ));
        let mut client = client;
        client
            .write_all(request.as_bytes())
            .await
            .expect("the request is written on the connection");
        let mut read = Vec::new();
        client
            .read_to_end(&mut read)
            .await
            .expect("the answer is read off the connection");
        drop(client);
        let _ = carrying.await;
        String::from_utf8_lossy(&read).into_owned()
    }

    /// RULE: a connection carried to a machine's own listener is answered by that listener — the
    /// status it set and the document it served — for the request the program wrote on it.
    #[tokio::test]
    async fn a_carried_connection_answers_with_what_the_machines_server_served() {
        let listeners: Arc<dyn MachineListeners> = Arc::new(Listening(BTreeMap::from([
            (8080u16, ("/token", "first-document")),
            (9090u16, ("/token", "second-document")),
        ])));
        // (what the case is, the port dialled, the request written, what the answer must carry)
        let rows: &[(&str, u16, &str, &str)] = &[
            (
                "the document one listener serves",
                8080,
                "GET /token HTTP/1.0\r\n\r\n",
                "first-document",
            ),
            (
                "the document another listener of the same machine serves",
                9090,
                "GET /token HTTP/1.0\r\n\r\n",
                "second-document",
            ),
            (
                "a path that server holds nothing at",
                8080,
                "GET /missing HTTP/1.0\r\n\r\n",
                "HTTP/1.0 404",
            ),
        ];
        for (case, port, request, expected) in rows {
            let answered = exchanged(Arc::clone(&listeners), *port, request).await;
            assert!(
                answered.contains(expected),
                "case {case:?}: expected {expected:?} in what the server wrote, got {answered:?}"
            );
        }
    }
}
