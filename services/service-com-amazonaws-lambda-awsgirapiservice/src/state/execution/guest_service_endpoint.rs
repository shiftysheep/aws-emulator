// SPDX-License-Identifier: CC0-1.0

//! The API ENDPOINT of this emulator, as the EXECUTION ENVIRONMENT serves it: the address a
//! service's own endpoint host resolves to inside a running function, and what answers a
//! connection opened there.
//!
//! A function does not only reach a service through the SDK its runtime bundles
//! ([`super::aws_api`]) or through the HTTP client of its own standard library
//! ([`super::guest_http`]). A deployment package may SHIP its own client library — an SDK
//! version the package pins, in a layer or vendored beside the handler, which is how a
//! function pins one at all — and such a library brings its own HTTP stack: it resolves the
//! service's endpoint host, OPENS A SOCKET to it, hands shake TLS on it and writes its own
//! signed request. For that code to reach the service, the endpoint has to be an address of
//! this execution environment that really answers — so this module is that address:
//!
//! * a host that names a service's OWN endpoint of AWS's naming
//!   ([`names_a_service_endpoint`]) — by that endpoint's own name, or with the name of what is
//!   addressed carried as a label in front of it, the VIRTUAL-HOSTED form an SDK that configures
//!   no endpoint builds for a bucket — resolves to this machine's loopback address
//!   ([`ENDPOINT_ADDRESS`]), which is where every plane this emulator opens is served
//!   ([`super::guest_resolver`]). A RESOURCE's own host is not one of them: what a control
//!   plane publishes for a resource is the `host:port` of the listener the core opened for it
//!   ([`::service_common::dialable_data_planes`]), and a connection to a resource resolves
//!   through that register instead;
//! * a connection opened to that address at the port a scheme implies ([`ENDPOINT_PORTS`]) is
//!   a pipe whose other end this module SERVES: the encryption is negotiated in band, so one
//!   address answers the `https://` a client dials and the `http://` it may dial instead, and
//!   a client that opened with a handshake is answered under a certificate issued FOR THE NAME
//!   it asked for ([`super::guest_endpoint_identity`]) — because such a client verifies the
//!   host it dialled against the certificate it was presented, as a client of AWS does — and
//!   every
//!   request read off it is handed to this emulator's own router over the in-process transport
//!   ([`::smithy_server_runtime::EmbeddedEmulator`]).
//!
//! WHAT ANSWERS is therefore not written here: the request reaches the same surface it reaches
//! at the emulator's own front door, AS THE CLIENT ADDRESSED IT — the same method, the same
//! `Host`, the same request target and the same body — and the credential it carries is
//! verified by the emulator's own authenticator, as it is for the identical request arriving
//! from outside this process. So a request a function's own SDK signed is authorized as that
//! SDK signed it, and one whose signature does not verify is refused there.
//!
//! Nothing leaves this process: no socket is opened, no host port is dialled and no name is
//! resolved against a host name service. Every bound is the host's — the connection's own
//! ceilings are the ones the seam that opened it applies ([`super::guest_socket`]), and what
//! one request may take is the core's own HTTP ceiling.

use std::future::Future;
use std::net::Ipv4Addr;
use std::pin::Pin;
use std::sync::Arc;

use ::bytes::Bytes;
use ::emulator_server::{ListenerConn, NativeHandler};
use ::http_body_util::Full;
use ::service_common::dialable_data_planes::DialablePlane;
use ::smithy_server_runtime::EmbeddedEmulator;
use aws_smithy_runtime_api::client::http::HttpConnector;
use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;

// The connection scaffolding and the bounds every address of this service answers under,
// stated and applied once ([`super::super::in_process_http_plane`]).
use super::super::in_process_http_plane as http_plane;

/// The address a service's own endpoint host resolves to inside the execution environment:
/// this machine's loopback, which is where this emulator serves everything it opens.
///
/// THE address of that interface, held once for the whole tree
/// (`service_common::data_plane_addressing::SERVED_LOOPBACK_ADDRESS`) so the name service of
/// this environment and the resolvers of a VPC cannot drift apart.
pub const ENDPOINT_ADDRESS: Ipv4Addr =
    ::service_common::data_plane_addressing::SERVED_LOOPBACK_ADDRESS;

/// The ports a service endpoint answers on: the two the schemes of a service endpoint URL
/// imply, which is what a client dialling `https://<host>` or `http://<host>` connects to.
const ENDPOINT_PORTS: &[u16] = &[443, 80];

/// The scheme a request read off this address is forwarded under: this emulator serves TLS,
/// and a service endpoint is published for a client that dials `https://`.
const FORWARDED_SCHEME: &str = "https";

/// The header describing the framing of the connection a request ARRIVED on, which the
/// forwarded leg does not speak: the body is handed over whole. Every other header the client
/// sent travels on under the name it sent it under — the `Host`, the `content-length` and the
/// signing fields included, because a client signs the headers it chooses to sign and a header
/// named in its own `SignedHeaders` that this leg did not carry cannot verify to the signature
/// it sent.
const CONNECTION_FRAMING: &str = "transfer-encoding";

/// Whether `host` names a SERVICE's own endpoint of AWS's naming — addressed by that endpoint's
/// own name, or VIRTUAL-HOSTED, with the addressed name carried as a label in front of it.
///
/// AWS names a service's own endpoint `<prefix>.<region>.<zone>` and its global one
/// `<prefix>.<zone>`, in the zones it publishes its endpoints in (the tree's one list of them,
/// `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`).
///
/// The SAME endpoint is also addressed with the name of what is being addressed put in FRONT of
/// it — `<name>.<prefix>.<region>.<zone>`, the form the object store publishes for a bucket
/// ("the bucket name is part of the domain name", `GetObject`'s own documentation) and the form
/// every AWS SDK builds for one by default, with no endpoint configured. That name resolves to
/// the service's endpoint and the service answers the request there, which is why the leading
/// label is read here as part of the ADDRESS rather than as a host of its own: the same reading
/// the sibling HTTP seam already attributes to that service
/// ([`super::guest_http`], whose endpoint prefix is the label beside the Region one), so the
/// two seams cannot disagree about which host is a service's endpoint.
///
/// A host whose service label stands BEHIND the Region one (`<resource>.<region>.<prefix>.<zone>`
/// — a search domain, a database cluster), and any host carrying more labels than the two forms
/// above, names a RESOURCE rather than a service: what a control plane publishes for a resource
/// of this emulator is the address of the listener the core opened for it, so such a host names
/// no endpoint here and resolves through that register instead.
#[must_use]
pub fn names_a_service_endpoint(host: &str) -> bool {
    let lowered = ::service_common::data_plane_addressing::host_only(host.trim())
        .trim_end_matches('.')
        .to_ascii_lowercase();
    endpoint_host(&lowered) || virtual_hosted_endpoint(&lowered)
}

/// Whether `lowered` — a host already case-folded and stripped of its port and its root dot — is
/// a service's own endpoint host itself: `<prefix>.<region>.<zone>`, or the global
/// `<prefix>.<zone>`.
fn endpoint_host(lowered: &str) -> bool {
    let Some(zone) = ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES
        .iter()
        .find(|suffix| lowered.ends_with(*suffix))
    else {
        return false;
    };
    let named = &lowered[..lowered.len() - zone.len()];
    let labels: Vec<&str> = named.split('.').collect();
    match labels.as_slice() {
        [service] => endpoint_prefix(service),
        [service, region] => endpoint_prefix(service) && super::guest_http::region_shaped(region),
        _ => false,
    }
}

/// Whether `lowered` addresses a service's own endpoint VIRTUAL-HOSTED: the name of what is
/// addressed as ONE label in front of that endpoint's host ([`endpoint_host`]).
///
/// One label, because that is the whole of this form — what stands in front of the endpoint is
/// the name of the thing addressed, and a host carrying more labels than that in front of a
/// service label is a RESOURCE's own host, whose listener this emulator publishes an address
/// for.
fn virtual_hosted_endpoint(lowered: &str) -> bool {
    lowered
        .split_once('.')
        .is_some_and(|(addressed, endpoint)| addressed_label(addressed) && endpoint_host(endpoint))
}

/// Whether `label` is a DNS label a name can be addressed under: the characters a host label
/// carries, beginning and ending with one that is not the separator, and no longer than a label
/// may be (`service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH`).
fn addressed_label(label: &str) -> bool {
    let alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !label.is_empty()
        && label.len() <= ::service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH
        && label
            .bytes()
            .all(|byte| alphanumeric(byte) || byte == b'-')
        && label.bytes().next().is_some_and(alphanumeric)
        && label.bytes().next_back().is_some_and(alphanumeric)
}

/// Whether `label` is shaped like the endpoint prefix of a service: the characters AWS names
/// one with.
fn endpoint_prefix(label: &str) -> bool {
    !label.is_empty()
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Whether a connection to `host`:`port` addresses this emulator's API endpoint inside the
/// execution environment: a service's own endpoint host, or the address such a host resolves
/// to ([`ENDPOINT_ADDRESS`], which a client that resolved the name itself connects to), on a
/// port a service endpoint answers on.
#[must_use]
pub fn addresses_the_api(host: &str, port: u16) -> bool {
    if !ENDPOINT_PORTS.contains(&port) {
        return false;
    }
    names_a_service_endpoint(host) || resolves_here(host)
}

/// Whether `host` is the address a service endpoint host resolves to in this environment —
/// written as a loopback address itself or as one of this machine's own names, which the
/// resolver of the environment answers with that same address, or as the address this emulator's
/// own interface is reached at from INSIDE A VPC
/// (`service_common::data_plane_addressing::names_the_in_vpc_served_address`), which is what the
/// VPC's own Resolver answers a client there for such a host
/// (`crate::state::execution::vpc_network::VpcAttachment::served_endpoint`): a client that
/// resolved the endpoint through either resolver and connected to what it was answered reaches
/// this emulator's API.
fn resolves_here(host: &str) -> bool {
    let named = host.trim().trim_start_matches('[').trim_end_matches(']');
    if ::service_common::data_plane_addressing::names_the_in_vpc_served_address(named) {
        return true;
    }
    named.parse::<::std::net::IpAddr>().map_or_else(
        |_| ::service_common::data_plane_addressing::names_the_loopback_interface(named),
        |address| address.is_loopback(),
    )
}

/// The API endpoint of this emulator, as one invocation reaches it: the in-process transport a
/// request read off a connection is handed to, and the core's TLS server for the handshake a
/// client opens with.
///
/// Clone-cheap, and held by the invocation's own seam ([`super::aws_api::AwsAccess`]) rather
/// than built per connection.
#[derive(Clone)]
pub struct ApiEndpoint {
    /// The in-process callback every request read off this address is dispatched through.
    callback: EmbeddedEmulator,
    /// The TLS server this address answers a handshake with: a certificate for the server
    /// name the client asked for ([`super::guest_endpoint_identity`]). `None` where this
    /// process could prepare none, and then the address serves the plaintext half alone.
    presented: Option<Arc<::rustls::ServerConfig>>,
}

/// Written by hand rather than derived: the callback and the TLS server carry no `Debug`, and
/// what is diagnosable here is whether a handshake can be run at all.
impl ::std::fmt::Debug for ApiEndpoint {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ApiEndpoint")
            .field("encrypted", &self.presented.is_some())
            .finish_non_exhaustive()
    }
}

impl ApiEndpoint {
    /// The endpoint reached through `callback`, with the TLS server that answers the
    /// handshakes opened on it.
    ///
    /// The TLS server is the PROCESS's one — one authority certifies every endpoint name this
    /// emulator answers under ([`super::guest_endpoint_identity`]) — so it is prepared once
    /// and cloned, rather than re-prepared for each endpoint this is built for.
    #[must_use]
    pub fn new(callback: EmbeddedEmulator) -> Self {
        Self {
            callback,
            presented: super::guest_endpoint_identity::presented(),
        }
    }

    /// This endpoint as a plane a connection is opened to: the pipe and the task that serves
    /// its other end are the register's own
    /// ([`::service_common::dialable_data_planes::served_in_process`]), so a connection to
    /// this address is opened and bounded exactly as one to any plane this emulator opened.
    ///
    /// `None` is passed for the core's TLS server there, because this handler reads byte 0
    /// itself: the encryption is negotiated in band, so one address answers both schemes.
    #[must_use]
    pub fn as_plane(&self) -> Arc<dyn DialablePlane> {
        ::service_common::dialable_data_planes::served_in_process(Arc::new(self.clone()), None)
    }

    /// ONE connection to this endpoint, as the seam that holds a running function's sockets
    /// opens one ([`as_plane`](Self::as_plane)): the stream answered is the CLIENT end of a
    /// pipe whose other end this module serves.
    ///
    /// Stated as a method of its own so a caller that holds this endpoint can open a connection
    /// to it without naming the register's own trait.
    pub async fn dialed(&self) -> ::std::io::Result<ListenerConn> {
        self.as_plane().dial(None).await
    }
}

impl NativeHandler for ApiEndpoint {
    /// One call per connection opened to this address. The handles are cloned into the
    /// connection's own future, which is what the `'static` handler contract asks for.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(serve_connection(
            self.callback.clone(),
            self.presented.clone(),
            conn,
        ))
    }
}

/// Speak HTTP/1.1 on one connection until the client closes it, answering each request from
/// this emulator's own router.
///
/// The connection, the in-band encryption and the panic containment are the scaffolding every
/// address of this service serves through
/// ([`super::super::in_process_http_plane::serve`]); what is this address's own is the answer
/// below.
async fn serve_connection(
    callback: EmbeddedEmulator,
    presented: Option<Arc<::rustls::ServerConfig>>,
    conn: ListenerConn,
) {
    http_plane::serve(
        conn,
        http_plane::Negotiation::ForTheNameAsked(presented),
        "this emulator's own API endpoint",
        move |parts, body| {
            let callback = callback.clone();
            async move { answer(callback, parts, body).await }
        },
    )
    .await;
}

/// Answer one request read off this address from this emulator's router.
///
/// `parts` and `body` are the request as the scaffolding above read it, inside every bound it
/// applies ([`super::super::in_process_http_plane::serve`]).
async fn answer(
    callback: EmbeddedEmulator,
    parts: ::http::request::Parts,
    body: Bytes,
) -> ::http::Response<Full<Bytes>> {
    let Some(forwarded) = forwarded(parts, body) else {
        return plain(400, "the request could not be read");
    };
    match callback.http_connector().call(forwarded).await {
        Ok(response) => {
            let status = response.status().as_u16();
            let mut answer = ::http::Response::builder().status(status);
            for (name, value) in response.headers().iter() {
                answer = answer.header(name, value);
            }
            let body = Bytes::from(
                response
                    .into_body()
                    .bytes()
                    .map(<[u8]>::to_vec)
                    .unwrap_or_default(),
            );
            answer
                .body(Full::new(body.clone()))
                .unwrap_or_else(|_| ::http::Response::new(Full::new(body)))
        }
        // The router is this same process, so this is no answer about a service; it is
        // reported as the request this address could not have served.
        Err(_) => plain(502, "this emulator did not answer the request"),
    }
}

/// The request this address hands the router, AS THE CLIENT ADDRESSED IT: the same method, the
/// same `Host`, the same request target and the same body, so the signature the client
/// computed over them is the one the emulator verifies.
///
/// `None` for a request whose own fields cannot be carried into one at all, which is a request
/// this address could not have served.
fn forwarded(parts: ::http::request::Parts, body: Bytes) -> Option<RtRequest> {
    let authority = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|host| host.to_str().ok())
        .map(str::to_string)
        .or_else(|| parts.uri.authority().map(::std::string::ToString::to_string))?;
    let target = parts
        .uri
        .path_and_query()
        .map_or_else(|| "/".to_string(), ::std::string::ToString::to_string);
    let mut request = ::http::Request::builder()
        .method(parts.method.clone())
        .uri(format!("{FORWARDED_SCHEME}://{authority}{target}"));
    for (name, value) in parts.headers.iter() {
        if name.as_str().eq_ignore_ascii_case(CONNECTION_FRAMING) {
            continue;
        }
        request = request.header(name, value);
    }
    let built = request.body(SdkBody::from(body.to_vec())).ok()?;
    RtRequest::try_from(built).ok()
}

/// One answer this address writes itself, for a request it did not hand the router: a plain
/// sentence under its status, which is what a client reads back off the connection.
fn plain(status: u16, stated: &str) -> ::http::Response<Full<Bytes>> {
    let body = Full::new(Bytes::from(stated.to_string()));
    ::http::Response::builder()
        .status(status)
        .header("content-type", "text/plain; charset=utf-8")
        .body(body.clone())
        .unwrap_or_else(|_| ::http::Response::new(body))
}

#[cfg(test)]
mod tests {
    use super::{addresses_the_api, names_a_service_endpoint};

    /// RULE: a host that names a SERVICE's own endpoint of AWS's naming — by that endpoint's own
    /// name or with the name of what is addressed as a label in FRONT of it, the virtual-hosted
    /// form — addresses this emulator's API, and one that names a RESOURCE's own endpoint,
    /// another zone or no AWS endpoint at all does not.
    ///
    /// The rows span what the rule generalises over: a regional endpoint, a global one, the
    /// dual-stack and short-form zones, another partition's zone, a prefix spelled with the
    /// characters AWS names one with, the virtual-hosted form of each of those endpoints and the
    /// shapes an addressed name takes in it (a bucket, a hyphenated and digit-carrying label, a
    /// label of the longest length a label may have and one past it), the RESOURCE hosts whose
    /// service label stands behind the Region one (a search domain, a database cluster), a host
    /// under no AWS endpoint zone, and the values that are no host at all.
    #[test]
    fn only_a_services_own_endpoint_host_names_this_emulators_api() {
        let rows: &[(&str, &str, bool)] = &[
            ("a regional endpoint", "sts.us-west-2.amazonaws.com", true),
            ("the same host in capitals", "STS.US-WEST-2.AMAZONAWS.COM", true),
            ("the same host spelling the root", "sts.us-west-2.amazonaws.com.", true),
            ("a global endpoint", "iam.amazonaws.com", true),
            ("a hyphenated prefix", "s3-control.eu-west-1.amazonaws.com", true),
            ("a prefix carrying a digit", "s3vectors.us-west-2.amazonaws.com", true),
            ("the dual-stack zone", "dynamodb.us-east-1.api.aws", true),
            ("another partition's zone", "sts.cn-north-1.amazonaws.com.cn", true),
            (
                "a search domain's own host",
                "search-things-abc.eu-west-1.es.amazonaws.com",
                false,
            ),
            (
                "a database cluster's own host",
                "cluster-x.cluster-abc.us-east-1.docdb.amazonaws.com",
                false,
            ),
            // The virtual-hosted form of a service endpoint: the addressed name as a label in
            // front of the endpoint host. "The bucket name is part of the domain name" —
            // `https://bucket-name.s3.region-code.amazonaws.com/key-name`, Amazon S3's
            // `GetObject` documentation — which is the address an SDK with no endpoint
            // configured builds.
            (
                "a virtual-hosted bucket",
                "bucket.s3.ap-southeast-4.amazonaws.com",
                true,
            ),
            (
                "the same host in capitals",
                "Bucket.S3.AP-SOUTHEAST-4.AMAZONAWS.COM",
                true,
            ),
            (
                "a virtual-hosted name carrying hyphens and digits",
                "logs-2026-archive.s3.us-west-2.amazonaws.com",
                true,
            ),
            (
                "a virtual-hosted name on a global endpoint",
                "bucket.s3.amazonaws.com",
                true,
            ),
            (
                "a virtual-hosted name on a hyphenated prefix",
                "ap-7-abcdef.s3-accesspoint.eu-west-1.amazonaws.com",
                true,
            ),
            (
                "a virtual-hosted name in the dual-stack zone",
                "bucket.s3.us-east-1.api.aws",
                true,
            ),
            (
                "a leading label that is no DNS label",
                "-bucket.s3.us-west-2.amazonaws.com",
                false,
            ),
            (
                "two labels in front of a service endpoint",
                "a.bucket.s3.us-west-2.amazonaws.com",
                false,
            ),
            ("a host under no AWS endpoint zone", "aws.amazon.com", false),
            ("this emulator's own address", "127.0.0.1", false),
            ("a documentation domain", "example.com", false),
            ("the zone itself", "amazonaws.com", false),
            ("no host at all", "", false),
        ];
        for (case, host, expected) in rows {
            let actual = names_a_service_endpoint(host);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} for {host:?}, got {actual}"
            );
        }
        // The BOUND on the addressed name, on the published length of a DNS label and one
        // character past it (`service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH`),
        // built rather than written out so the two rows differ in that one character alone.
        let longest = ::service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH;
        for (case, length, expected) in [
            ("the longest label a name may carry", longest, true),
            ("one character past that length", longest + 1, false),
        ] {
            let host = format!("{}.s3.us-west-2.amazonaws.com", "b".repeat(length));
            let actual = names_a_service_endpoint(&host);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected} for a name of {length} characters, got \
                 {actual}"
            );
        }
    }

    /// RULE: a connection addresses this emulator's API when it names a service endpoint — or
    /// the address one resolves to — on a port a service endpoint answers on, and nothing else
    /// does.
    ///
    /// The rows differ along what the rule generalises over: which address form the client
    /// connected to (the name, the address the name resolves to, one of this machine's own
    /// names, the IPv6 loopback literal), and which port it dialled (the two a scheme implies,
    /// and a port of a resource's own plane).
    #[test]
    fn a_connection_addresses_the_api_at_the_port_a_scheme_implies() {
        let rows: &[(&str, &str, u16, bool)] = &[
            ("the endpoint host over https", "sts.us-west-2.amazonaws.com", 443, true),
            ("the endpoint host over http", "sts.us-west-2.amazonaws.com", 80, true),
            (
                "the virtual-hosted form of an endpoint over https",
                "bucket.s3.us-west-2.amazonaws.com",
                443,
                true,
            ),
            (
                "the same host on a resource's own port",
                "bucket.s3.us-west-2.amazonaws.com",
                5432,
                false,
            ),
            ("the address it resolves to", "127.0.0.1", 443, true),
            ("this machine's own name", "localhost", 443, true),
            ("the IPv6 loopback literal", "[::1]", 443, true),
            ("the same address over http", "127.0.0.1", 80, true),
            ("a port no service endpoint answers on", "127.0.0.1", 27017, false),
            (
                "the endpoint host on a resource's own port",
                "sts.us-west-2.amazonaws.com",
                5432,
                false,
            ),
            ("another host of this network", "10.0.7.9", 443, false),
            ("a documentation domain", "example.com", 443, false),
            (
                "a resource's own host",
                "cluster-x.cluster-abc.us-east-1.docdb.amazonaws.com",
                443,
                false,
            ),
        ];
        for (case, host, port, expected) in rows {
            let actual = addresses_the_api(host, *port);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} for {host:?}:{port}, got {actual}"
            );
        }
    }
}
