// SPDX-License-Identifier: CC0-1.0

//! The relay address `GetIceServerConfig` announces, read off an emulator that is SERVED ON A
//! REAL SOCKET and then DIALLED there by the holder of the answer.
//!
//! The RULE asserted here: every `IceServer$Uris` entry of the answer names the address THIS
//! CALLER reached this emulator at where this process answers on the host it names — the
//! authority its call carried, port and all — and otherwise the socket the core published when
//! it bound, so the address an ICE agent is handed is one its holder can open a connection to.
//!
//! What this suite adds to the in-process cover of the same rule (`turn_relay_address.rs`, over
//! the addressings a call can carry and the bases a process can be served at) is the one thing
//! in-process dispatch cannot show: the port the announcement carries is the one the OPERATING
//! SYSTEM assigned this process, not a base a test wrote, and the announced authority is
//! resolved out of the answer and then judged as the hop a client takes after reading `Uris` —
//! the announced port is the one BOUND here, and then the address is DIALLED and must accept
//! the connection, or it is the one the CALLER stated it reached this emulator at, which this
//! process cannot dial because it cannot see past the mapping or the front end that carries it.
//! A port that is neither — the symptom this suite exists to catch — fails here on the answer
//! itself, and one that claims this socket fails at the connection rather than at an assertion
//! about text.
//!
//! The rows differ along how the asking client reaches this process: its own address, the same
//! socket by the loopback NAME a resolver answers with that interface, the IPv6 loopback
//! literal, a port of this host that nothing here binds, one of AWS's own endpoint hosts with
//! no port and with the front-door port this caller dialled, and a front end re-addressing the
//! call while stating another address as the one its client dialled. A row whose caller stated
//! an address of this emulator is announced that address — this process cannot see past a port
//! mapping or a forwarding front end, so the address the caller is already talking to is the
//! one it can dial — and every other row is announced the bound socket, which must answer.
//!
//! The socket this suite binds terminates no TLS, while a served emulator's data port does, so
//! what a row asserts about an announced URI is its AUTHORITY; the URI form itself is pinned by
//! the suite above. Nothing here waits a span out: every step is a call this suite makes.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use engine::InMemoryEngine;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::{
    ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState as SignalingState,
    SignalingChannel,
};
use smithy_server_runtime::MultiServiceRouter;

/// The route `GetIceServerConfig` is served at.
const GET_ICE_SERVER_CONFIG: &str = "/v1/get-ice-server-config";

/// One answer read back off the socket: the status line's code and the body.
struct Answered {
    status: u16,
    body: String,
}

/// One request written onto the socket this emulator is bound on, with the whole answer read
/// back.
///
/// `connection: close` so the server closes the socket after answering and the read ends on
/// EOF, which needs nothing of the response but its status line and its body.
fn exchange(port: u16, host: &str, headers: &[(String, String)], body: &str) -> Answered {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to the bound port");
    let mut request = format!("POST {GET_ICE_SERVER_CONFIG} HTTP/1.1\r\nhost: {host}\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!(
        "content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    ));
    stream
        .write_all(request.as_bytes())
        .expect("write the request");
    let mut answered = Vec::new();
    stream
        .read_to_end(&mut answered)
        .expect("read the whole answer");
    let head_end = answered
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| {
            panic!(
                "an answer with a head: {:?}",
                String::from_utf8_lossy(&answered)
            )
        });
    let head = String::from_utf8_lossy(&answered[..head_end]).into_owned();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("an answer with a status line: {head:?}"));
    Answered {
        status,
        body: String::from_utf8_lossy(&answered[head_end + 4..]).into_owned(),
    }
}

/// `GetIceServerConfig` for `arn`, written onto the bound socket by a client that reached this
/// process at `host` and whatever a front end `stated` about where its own client dialled.
async fn get_ice_server_config(
    port: u16,
    case: &str,
    host: &str,
    stated: &[(&str, &str)],
    arn: &str,
) -> serde_json::Value {
    let mut headers = vec![
        (
            "content-type".to_string(),
            "application/json".to_string(),
        ),
        (
            "authorization".to_string(),
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=00"
                .to_string(),
        ),
    ];
    headers.extend(
        stated
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    );
    let body = serde_json::json!({ "ChannelARN": arn }).to_string();
    let (host, case_owned) = (host.to_string(), case.to_string());
    let answered = tokio::task::spawn_blocking(move || exchange(port, &host, &headers, &body))
        .await
        .expect("the socket exchange runs to completion");
    assert_eq!(
        answered.status, 200,
        "case {case_owned:?}: expected HTTP 200 over the socket, got {} / {}",
        answered.status, answered.body
    );
    serde_json::from_str(&answered.body).unwrap_or_else(|error| {
        panic!("case {case_owned:?}: the answer must be JSON: {error} / {}", answered.body)
    })
}

/// This service over one engine, SERVED on a socket the operating system assigns: the port it
/// is bound on, the engine behind it, and the router, which the caller keeps alive for as long
/// as the socket is to answer.
///
/// The base a served emulator publishes for itself is the one the long-lived serve path hands
/// the router when it binds (`EmulatorService::serving_at`), so the base is set here to the
/// `https` URL of the port bound above, exactly as that path would.
async fn served_on_a_socket() -> (u16, Arc<InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise the announced address, not SigV4: each request carries a credential
    // scope so the router can name the service, but no signature.
    router.set_request_authentication(false);
    router.register_service(signaling::EmulatedService::new(Arc::clone(&engine)));
    let (endpoint, mut router) = emulator_server::serve_on_ephemeral_port(router).await;
    let port: u16 = endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("an endpoint with a port, got {endpoint:?}"));
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(&format!("https://127.0.0.1:{port}"))
            .expect("a base URL the router accepts"),
    );
    (port, engine, router)
}

/// Put a channel in the registry the way the Kinesis Video control plane's
/// `CreateSignalingChannel` does.
fn seed_channel(engine: &InMemoryEngine, arn: &str) {
    let channel = SignalingChannel::from_arn(arn)
        .unwrap_or_else(|| panic!("{arn} must parse as a signaling channel ARN"));
    assert!(
        engine
            .state::<SignalingState>()
            .lock()
            .register_channel(channel),
        "the registry must accept the seeded channel {arn}"
    );
}

/// Every authority the answer announces, read back out of each `Uris` entry of each `IceServer`
/// with the tree's own reading of which address a URI names.
fn announced_authorities(case: &str, answer: &serde_json::Value) -> Vec<String> {
    let servers = answer["IceServerList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no IceServerList in {answer}"));
    assert_eq!(
        servers.len(),
        signaling::state::OFFERED_RELAYS,
        "case {case:?}: expected one ICE server per offered relay, got {servers:?}"
    );
    let mut authorities = Vec::new();
    for server in servers {
        let uris = server["Uris"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no Uris in {server}"));
        assert!(
            !uris.is_empty(),
            "case {case:?}: an ICE server must offer at least one relay URI, got {server}"
        );
        for uri in uris {
            let uri = uri
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a Uri is not a string"));
            authorities.push(
                service_common::data_plane_addressing::announced_uri_authority(uri).to_string(),
            );
        }
    }
    authorities
}

/// One row: how the asking client reaches this process, and the authority the answer must then
/// announce.
struct Row {
    case: &'static str,
    /// The `Host` the call carries; `None` for the bound socket's own address.
    host: Option<&'static str>,
    /// What a front end states about the address its client dialled it at, if anything.
    stated: &'static [(&'static str, &'static str)],
    /// The authority every relay URI of the answer must name.
    announced: Announced,
    /// The channel the call asks about: its name and region are part of no answer, so they
    /// differ with the rows.
    arn: &'static str,
}

/// What a row's answer must announce.
enum Announced {
    /// The socket this process is bound on — what a caller that stated no address of this
    /// emulator is handed.
    TheBoundSocket,
    /// The address the CALLER itself stated it reached this emulator at, with `{port}` standing
    /// for the port bound here: this process cannot see past a port mapping or a forwarding
    /// front end, so the address a caller says it is talking to is the one address it is known
    /// to be able to dial.
    TheAddressTheCallerStated(&'static str),
}

/// The port a front-end row states is below the range the operating system assigns a loopback
/// listener (Linux's `ip_local_port_range`, 32768 upwards), so it can never name the socket
/// bound here.
const ROWS: &[Row] = &[
    Row {
        case: "a client that dialled this socket by address",
        host: None,
        stated: &[],
        announced: Announced::TheBoundSocket,
        arn: "arn:aws:kinesisvideo:us-west-2:123456789012:channel/bound-socket-address/1700000000",
    },
    Row {
        case: "a client that dialled this socket by its loopback name",
        host: Some("localhost:{port}"),
        stated: &[],
        announced: Announced::TheAddressTheCallerStated("localhost:{port}"),
        arn: "arn:aws:kinesisvideo:eu-west-1:000000000001:channel/bound-socket-name/1700000001",
    },
    Row {
        case: "a client stating the IPv6 loopback literal",
        host: Some("[::1]:{port}"),
        stated: &[],
        announced: Announced::TheAddressTheCallerStated("[::1]:{port}"),
        arn: "arn:aws:kinesisvideo:eu-north-1:123456789012:channel/bound-socket-ipv6/1700000004",
    },
    Row {
        case: "a client stating a port of this host that nothing here binds",
        host: Some("127.0.0.1:9463"),
        stated: &[],
        announced: Announced::TheAddressTheCallerStated("127.0.0.1:9463"),
        arn: "arn:aws:kinesisvideo:ap-southeast-2:999999999999:channel/bound-socket-port/17",
    },
    Row {
        case: "a caller that resolves AWS's own endpoint hosts",
        host: Some("kinesisvideo.eu-central-1.amazonaws.com"),
        stated: &[],
        announced: Announced::TheBoundSocket,
        arn: "arn:aws:kinesisvideo:eu-central-1:123456789012:channel/bound-socket-aws/1700000002",
    },
    Row {
        case: "one of AWS's own endpoint hosts carrying the front-door port this caller dialled",
        host: Some("kinesisvideo.eu-central-1.amazonaws.com:{port}"),
        stated: &[],
        announced: Announced::TheBoundSocket,
        arn: "arn:aws:kinesisvideo:eu-central-1:123456789012:channel/bound-socket-dialled/17",
    },
    Row {
        case: "a front end re-addressing the call, stating another address as its client's",
        host: None,
        stated: &[("x-forwarded-host", "127.0.0.1:9463")],
        announced: Announced::TheAddressTheCallerStated("127.0.0.1:9463"),
        arn: "arn:aws:kinesisvideo:sa-east-1:123456789012:channel/bound-socket-front/1700000003",
    },
];

/// RULE, end to end over a bound socket: every relay URI the answer carries names the address
/// this caller reached this process at, else the socket this process is bound on — and an
/// announced address that names the bound port ACCEPTS the connection its holder opens.
#[tokio::test(flavor = "multi_thread")]
async fn every_announced_relay_authority_answers_at_the_socket_this_process_is_bound_on() {
    let (port, engine, _router) = served_on_a_socket().await;
    // The socket `serve_on_ephemeral_port` bound.
    let bound = format!("127.0.0.1:{port}");

    for row in ROWS {
        let case = row.case;
        seed_channel(&engine, row.arn);
        let host = row.host.map_or_else(
            || bound.clone(),
            |host| match host.contains("{port}") {
                // The addressings that name THIS port: the loopback name and the IPv6 literal
                // of the very socket bound here, and one of AWS's own hosts carrying its port.
                true => host.replace("{port}", &port.to_string()),
                false => host.to_string(),
            },
        );
        let expected = match row.announced {
            Announced::TheBoundSocket => bound.clone(),
            Announced::TheAddressTheCallerStated(stated) => {
                stated.replace("{port}", &port.to_string())
            }
        };

        let answer = get_ice_server_config(port, case, &host, row.stated, row.arn).await;
        let authorities = announced_authorities(case, &answer);
        // The port this CALLER stated it reached this emulator at: a front end's statement,
        // else the `Host` it wrote. One of the two ports below is the only thing an
        // announcement may carry.
        let stated_port = service_common::data_plane_addressing::addressed_port(Some(
            row.stated
                .iter()
                .find(|(name, _)| {
                    *name == service_common::data_plane_addressing::FORWARDED_HOST_HEADER
                })
                .map_or(host.as_str(), |(_, value)| value),
        ))
        .and_then(|stated| u16::try_from(stated).ok());
        for authority in &authorities {
            assert_eq!(
                authority, &expected,
                "case {case:?}: expected every relay URI to name {expected:?}, got \
                 {authorities:?}"
            );
            // What the value is FOR: the holder dials the address it reads out of the URI.
            let announced_port = service_common::data_plane_addressing::addressed_port(Some(
                authority.as_str(),
            ))
            .and_then(|port| u16::try_from(port).ok())
            .unwrap_or_else(|| panic!("case {case:?}: {authority:?} names no port to dial"));
            // Falsifiable without a dial, which is what the mapped rows need: the announced
            // port is either the one BOUND here or the one the CALLER stated it reached this
            // emulator at. A port that is neither came from nowhere — the symptom this suite
            // exists to catch — and no reading of the request can produce it.
            assert!(
                announced_port == port || Some(announced_port) == stated_port,
                "case {case:?}: the announced relay authority must name the port bound here \
                 ({port}) or the port the caller stated it reached this emulator at \
                 ({stated_port:?}), got {authority:?}"
            );
            // And where it names the bound port, that socket must accept the connection its
            // holder opens. A port a caller stated for itself is that caller's own address,
            // reached through a mapping or a front end this process cannot see past, so only
            // its own network resolves it.
            if announced_port == port {
                let dialled = tokio::task::spawn_blocking(move || {
                    TcpStream::connect(("127.0.0.1", announced_port)).is_ok()
                })
                .await
                .expect("the dial runs to completion");
                assert!(
                    dialled,
                    "case {case:?}: the announced relay authority {authority:?} must accept the \
                     connection its holder opens"
                );
            }
        }

        // A repeat call inside the issuance's lifetime re-addresses the held set onto the same
        // socket: no viewer is ever handed an address its own call did not reach.
        let repeated = get_ice_server_config(port, case, &host, row.stated, row.arn).await;
        let repeated_authorities = announced_authorities(case, &repeated);
        assert_eq!(
            repeated_authorities, authorities,
            "case {case:?}: a repeat call must announce the same socket, got \
             {repeated_authorities:?}"
        );
    }
}
