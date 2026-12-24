// SPDX-License-Identifier: CC0-1.0

//! The AWS-owned PUBLIC-ADDRESS host served beside this service's API: `checkip.amazonaws.com`,
//! the address a client reads its OWN address off before it writes that address into a `/32`
//! security-group ingress rule.
//!
//! # The rule this module implements
//!
//! The host answers `GET /` with HTTP 200 and a body that is exactly one canonical IPv4 dotted
//! quad followed by a single newline — the address the caller is seen at — under a plain-text
//! media type, and nothing else: no envelope, no credential and no API action. It is the step
//! the documented procedure for authorising your own address starts at, so a client that pipes
//! this host's output into `AuthorizeSecurityGroupIngress` has to be given an address it can put
//! a `/32` after.
//!
//! The ADDRESS is read, never invented ([`caller_address`]): a request a front end relayed
//! states the client's own address in the hop header that carries it, and a request that reached
//! this process directly was made by a client on the host this process serves, whose address is
//! therefore the interface this emulator's listeners are bound on. There is no third source, and
//! no part of the request is echoed: a stated address is PARSED and the body is rendered from the
//! parsed value, so nothing a caller writes reaches the body except as an address.
//!
//! # What authorises one
//!
//! Nothing, because nothing authorises one at AWS: this host is served ANONYMOUSLY — a plain
//! HTTPS `GET` with no SigV4 signature, no credential and no account behind it — which is the
//! whole point of it (a client reads its address off it BEFORE it has anything to authorise with).
//! So the surface checks no credential, and it is drawn to be worth nothing to an unauthenticated
//! caller in exchange: it reads no state of the account, reports nothing the request did not
//! already carry or the caller did not already dial, and writes nothing at all.
//!
//! # Where it is served
//!
//! That address names no operation of this model (every one of them is an `ec2Query` `POST /`
//! carrying `Action=`), so the same two seams carry it as carry every other non-modelled plane of
//! this tree: [`Service::can_handle`](smithy_server_runtime::Service::can_handle) claims the host
//! ([`claims`]), and
//! [`Service::override_routing_error`](smithy_server_runtime::Service::override_routing_error)
//! answers it ([`serve`]) — which is also BEFORE authentication, because this host is reached by
//! an unsigned request that carries no credential at all.
//!
//! A client that resolves AWS's own names reaches the host itself; a client configured with THIS
//! emulator's one endpoint resolves no such name and reaches that endpoint's ROOT, which is all
//! of the address read such a client can address — the host's whole surface IS its root, so there
//! is no path for it to carry the host in, as the reserved data-plane path carries one for a
//! plane published under a path (`service_common::data_plane_addressing`). Both are one reading
//! ([`AddressRead`]).
//!
//! The claim is drawn as narrowly as the host publishes: the root path and the two read methods,
//! on that host, on the host a front end states for it, or on this emulator's own address — never
//! on another service's endpoint, and never on a request that names a service out of band.
//! Anything else is no address read and is left to the front door.

use super::*;

/// The host AWS publishes the caller's own public address at, in the case a `Host` header is
/// compared in (lowercase; the comparison lowercases the request's).
///
/// Recorded behaviour: this model declares no endpoint of that name — it is not an API endpoint
/// at all — so the host is named here, beside the handler that answers it.
pub const PUBLIC_ADDRESS_HOST: &str = "checkip.amazonaws.com";

/// The one path the public-address host serves: its root.
pub const PUBLIC_ADDRESS_PATH: &str = "/";

/// The methods a read of the caller's address is made with: `GET` carries the address and `HEAD`
/// answers the same response without its body.
const READ_METHODS: [&str; 2] = ["GET", "HEAD"];

/// The media type the address is served under: plain text, which is what a body consisting of one
/// address and a newline is.
const ADDRESS_CONTENT_TYPE: &str = "text/plain";

/// The character a reported address is followed by — the single newline the body ends with, which
/// is what lets a client read the address with a line reader.
const ADDRESS_TERMINATOR: char = '\n';

/// The header a front end states the address of the client that reached it in, read first by
/// [`caller_address`]: the hop that terminated the client's connection is the only thing that
/// still knows which address opened it.
pub const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";

/// The most BYTES of that header's first element this reads. The longest IP literal is 45
/// characters (an IPv6 address with an embedded IPv4 one), each of them ASCII, so a value past
/// this bound is no address at all — and the bound is read off the length rather than by walking
/// the value, so a long header sets off no work proportional to itself.
const MAX_STATED_ADDRESS_CHARS: usize = 45;

/// What this surface reads off a request to decide whether it is an address read, in the two
/// shapes the framework hands a request in: the request's PARTS at the claim seam
/// ([`claims`]) and the runtime-API request at the serving seam ([`serve`]).
///
/// Composed once, so the seam that CLAIMS a request and the one that ANSWERS it cannot read it
/// differently.
struct AddressRead<'a> {
    /// The request method.
    method: &'a str,
    /// Its path, with any scheme and authority removed.
    path: &'a str,
    /// The authority it ADDRESSED: the request target's own when it carries one, else its
    /// `Host`.
    addressed: Option<&'a str>,
    /// The authority a front end states the client dialled, when the request reached this
    /// process through one.
    forwarded: Option<&'a str>,
    /// Whether anything in the request names a SERVICE out of band — a SigV4 credential scope
    /// or an `X-Amz-Target` — which no address read carries.
    names_a_service_out_of_band: bool,
    /// Whether the address the request was SENT TO is one this emulator published for ANOTHER
    /// service's resource data plane, which makes the request that plane's
    /// ([`AddressRead::reaches_the_emulators_own_root`]).
    ///
    /// A QUESTION rather than an answer, because answering it reads an engine-wide register and
    /// every request of every service of this emulator passes this claim: it is asked only for
    /// the request the rest of the reading has already admitted, so a request that is no address
    /// read at all — which is almost all of them — costs nothing.
    answered_by_another_service: &'a dyn Fn() -> bool,
}

impl AddressRead<'_> {
    /// Whether this request is the one read the public-address host publishes.
    ///
    /// A client that resolves AWS's own names reaches that host itself (by the authority it
    /// addressed, or by the one a front end states for it, which is the only statement of it
    /// that survives the hop); a client configured with THIS emulator's one endpoint resolves
    /// no such name and reaches that endpoint's ROOT instead, which is the whole of the address
    /// read such a client can address — the path carries nothing, because the host's entire
    /// surface IS its root.
    fn is_the_address_read(&self) -> bool {
        self.path == PUBLIC_ADDRESS_PATH
            && READ_METHODS.contains(&self.method)
            && (addresses_the_public_address_host(self.addressed)
                || addresses_the_public_address_host(self.forwarded)
                || self.reaches_the_emulators_own_root())
    }

    /// Whether the request addressed the ROOT of this emulator's own endpoint, as a client that
    /// resolves none of AWS's names does.
    ///
    /// Drawn so it can take no request another surface answers:
    ///
    /// * the host is one this process ANSWERS ON — the loopback interface by any of its
    ///   spellings, the address an operator bound it on, or any host under a wildcard bind
    ///   (`service_common::data_plane_addressing::host_names_the_bound_interface`) — and NOT an
    ///   endpoint AWS itself publishes, so every service's own endpoint, this service's
    ///   included, keeps answering as the service it names;
    /// * the address is not one this emulator PUBLISHED for another service's resource data
    ///   plane. Such an address is on this very machine, so every reading above admits it, and
    ///   nobody can read a service off a `host:port` — so the register the publishing service
    ///   recorded it in is asked
    ///   (`service_common::published_data_planes::answered_by_another_service`), and a request
    ///   sent there is that plane's whatever its path spells. Without that question an api
    ///   whose own endpoint serves its ROOT path, a function URL and every other plane
    ///   published on an address of this machine has two claimants for a read of its root, and
    ///   the front door then answers a routing failure in place of the plane's own answer;
    /// * nothing in the request names a service out of band, so no request of an SDK client is
    ///   ever taken for an address read.
    fn reaches_the_emulators_own_root(&self) -> bool {
        use ::service_common::data_plane_addressing::{
            addresses_an_aws_endpoint, host_names_the_bound_interface, host_only,
        };
        !self.names_a_service_out_of_band
            && self.addressed.is_some_and(|authority| {
                let host = host_only(authority);
                !addresses_an_aws_endpoint(host) && host_names_the_bound_interface(host)
            })
            && !(self.answered_by_another_service)()
    }
}

/// Whether `parts` is a read of the caller's own address — the claim seam's reading of
/// [`AddressRead`].
///
/// Every other request is left unclaimed rather than answered: this host publishes one address
/// read, and a request outside it is for something this emulator does not serve.
///
/// `engine` is the one shared store, read for the register of addresses this emulator has
/// published for other services' data planes ([`AddressRead::answered_by_another_service`]);
/// nothing of this service's own is read here, and nothing is written. `signing_name` is THIS
/// service's, so its own published addresses are not read as another's.
pub fn claims<Eng: Send + Sync + 'static>(
    engine: &Eng,
    signing_name: &str,
    parts: &::http::request::Parts,
) -> bool {
    let forwarded = ::service_common::data_plane_addressing::forwarded_authority(&parts.headers);
    let addressed = ::service_common::data_plane_addressing::addressed_authority_of(
        parts.uri.authority().map(::http::uri::Authority::as_str),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    );
    AddressRead {
        answered_by_another_service: &|| {
            ::service_common::published_data_planes::address_answers_another_service(
                engine,
                addressed,
                signing_name,
            )
        },
        method: parts.method.as_str(),
        path: parts.uri.path(),
        addressed,
        forwarded: forwarded.as_deref(),
        names_a_service_out_of_band: ::emulator_server::service_from_sigv4(&parts.headers).is_some()
            || ::emulator_server::service_from_sigv4_query(&parts.uri).is_some()
            || ::emulator_server::service_from_target(&parts.headers).is_some(),
    }
    .is_the_address_read()
}

/// [`claims`] for the runtime-API request the serving seam is handed: the same reading, off the
/// shape that seam holds.
///
/// A credential scope is read off the `Authorization` header and off a presigned target's own
/// query parameter, and a target off `X-Amz-Target`, which is where the framework's own readers
/// find them — this seam is handed a request whose headers it reads by name rather than a
/// `HeaderMap` those readers take.
///
/// `engine` and `signing_name` are read for the same register question the claim makes, off
/// the address THIS shape states ([`claims`]), so the seam that claims a request and the one
/// that answers it cannot disagree about an address another service published.
fn claims_request<Eng: Send + Sync + 'static>(
    engine: &Eng,
    signing_name: &str,
    req: &RtRequest,
) -> bool {
    let header = |name: &str| req.headers().get(name);
    let addressed = ::service_common::data_plane_addressing::addressed_authority(
        req.uri(),
        header(::http::header::HOST.as_str()),
    );
    AddressRead {
        answered_by_another_service: &|| {
            ::service_common::published_data_planes::address_answers_another_service(
                engine,
                addressed,
                signing_name,
            )
        },
        method: req.method(),
        path: ::service_common::request_path(req.uri()),
        addressed,
        forwarded: header(::service_common::data_plane_addressing::FORWARDED_HOST_HEADER),
        names_a_service_out_of_band: header(::http::header::AUTHORIZATION.as_str()).is_some()
            || header(AMZ_TARGET_HEADER).is_some()
            || req.uri().contains(PRESIGNED_CREDENTIAL_PARAMETER),
    }
    .is_the_address_read()
}

/// The header an awsJson client names the operation it is calling in, which no address read
/// carries.
const AMZ_TARGET_HEADER: &str = "x-amz-target";

/// The query parameter a PRESIGNED request carries its credential scope in, which no address
/// read carries either.
const PRESIGNED_CREDENTIAL_PARAMETER: &str = "X-Amz-Credential";

/// Whether the authority a request addressed is the public-address host, with any userinfo and
/// port removed and the case a client wrote it in ignored, as a `Host` header is compared.
fn addresses_the_public_address_host(addressed: Option<&str>) -> bool {
    addressed.is_some_and(|authority| {
        ::service_common::data_plane_addressing::host_only(authority)
            .eq_ignore_ascii_case(PUBLIC_ADDRESS_HOST)
    })
}

/// Answer one read of the caller's address, or `None` for a request this host does not serve —
/// which the front door answers instead.
///
/// A pure READ: it reports an address and writes nothing, so reading it twice answers the same and
/// changes nothing a later caller sees. A `HEAD` answers the same response without its body, which
/// is what that method is.
pub fn serve<Eng: Send + Sync + 'static>(
    engine: &Eng,
    signing_name: &str,
    req: &RtRequest,
) -> Option<RtResponse> {
    if !claims_request(engine, signing_name, req) {
        return None;
    }
    let body = address_body(caller_address(req.headers().get(FORWARDED_FOR_HEADER)));
    let carries_the_body = req.method() == "GET";
    let mut response = RtResponse::new(
        ::aws_smithy_runtime_api::http::StatusCode::try_from(200)
            .expect("200 is a valid status code"),
        if carries_the_body {
            ::aws_smithy_types::body::SdkBody::from(body.clone())
        } else {
            ::aws_smithy_types::body::SdkBody::empty()
        },
    );
    response
        .headers_mut()
        .insert("content-type", ADDRESS_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("content-length", body.len().to_string());
    Some(response)
}

/// The address the caller of this request is seen at, as a canonical IPv4 dotted quad.
///
/// `stated_forwarded_for` is the value of [`FORWARDED_FOR_HEADER`] the request carried, if any.
/// Two sources, in the order a server behind a front end reads them, and no third:
///
/// * the address the FRONT END states the client dialled it from, whose first element is the
///   client's own — the only statement of that address that survives the hop. It is parsed as an
///   address and the body is rendered from the parsed value, so a value that is not one is not
///   read and nothing a caller wrote is echoed;
/// * otherwise the interface this emulator's listeners are BOUND on
///   (`emulator_server::bind_address_from_env`): a request that reached this process directly was
///   made by a client on the host this process serves, and that interface is the address such a
///   client is seen at.
///
/// The loopback address closes it, for the deployments whose bind names no single IPv4 address a
/// caller could be seen at — a wildcard bind, an IPv6 one, and one this process cannot read —
/// because every caller of such a process still reaches it on the host it runs on.
pub fn caller_address(stated_forwarded_for: Option<&str>) -> ::std::net::Ipv4Addr {
    stated_client_address(stated_forwarded_for)
        .or_else(bound_interface_address)
        .unwrap_or(::std::net::Ipv4Addr::LOCALHOST)
}

/// The client address the front-end hop stated, when it stated one that is an IPv4 address: the
/// first element of [`FORWARDED_FOR_HEADER`], which is the client's own, bounded at
/// [`MAX_STATED_ADDRESS_CHARS`].
fn stated_client_address(stated_forwarded_for: Option<&str>) -> Option<::std::net::Ipv4Addr> {
    let first = stated_forwarded_for?.split(',').next()?.trim();
    if first.len() > MAX_STATED_ADDRESS_CHARS {
        return None;
    }
    first.parse::<::std::net::Ipv4Addr>().ok()
}

/// The IPv4 interface this emulator's listeners are bound on, when the bind names one address:
/// `None` for a wildcard bind, for an IPv6 bind and for a bind this process cannot read at all.
fn bound_interface_address() -> Option<::std::net::Ipv4Addr> {
    match ::emulator_server::bind_address_from_env().ok()? {
        ::std::net::IpAddr::V4(address) if !address.is_unspecified() => Some(address),
        _ => None,
    }
}

/// The body one address read answers: the address and the single newline that closes it.
pub fn address_body(address: ::std::net::Ipv4Addr) -> String {
    format!("{address}{ADDRESS_TERMINATOR}")
}
