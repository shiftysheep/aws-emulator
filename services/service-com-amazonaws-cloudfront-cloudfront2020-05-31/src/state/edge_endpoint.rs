// SPDX-License-Identifier: CC0-1.0

//! The ADDRESSES this service publishes for the traffic it serves, and the listeners that
//! answer there.
//!
//! Two members are such an address. `Distribution$DomainName` is "the domain name that
//! CloudFront assigns when you create a distribution" — "for example:
//! d111111abcdef8.cloudfront.net" — the address a VIEWER is handed: a client takes it and
//! fetches `https://<it>/<object>`.
//!
//! It is an address a client DIALS, so it has to be an address this emulator ANSWERS on
//! AND a client of this emulator can REACH: a name in a zone this emulator does not serve
//! resolves to nothing on the machine it runs on — the host AWS itself would answer for is
//! reached nowhere near this process. It is also a HOST and nothing else: a client composes
//! `https://<it>/<object>` from the value, points a DNS record at it and hands it to a TLS
//! client as the name to present, so a value carrying a scheme or a URI PATH is not an address
//! at all — a client would have to take it apart before it could dial anything. So what a
//! distribution publishes is the `host:port` of the listener this service opened for it
//! ([`EdgeEndpoint::authority`]), which a client on this machine dials as given
//! ([`super::ComAmazonawsCloudfrontCloudfront20200531State::create_distribution`]).
//!
//! `ConnectionGroup$RoutingEndpoint` is NOT such an address: "the routing endpoint (also known
//! as the DNS name) that is assigned to the connection group" is the name a client installs as
//! the TARGET of the DNS record pointing a tenant's domain at the group, so what the member
//! carries is a DNS NAME in the zone this service assigns its own resources names in
//! ([`super::ComAmazonawsCloudfrontCloudfront20200531State::published_routing_endpoint`]) and
//! never a socket authority. WHERE this emulator answers that group's viewers is the listener
//! opened here
//! ([`super::ComAmazonawsCloudfrontCloudfront20200531State::connection_group_listener_authority`]),
//! which serves the TENANT domains the group routes rather than the routing endpoint itself —
//! a viewer that addresses the routing endpoint reaches no tenant on AWS either.
//!
//! The listener is opened through the core (`engine.listeners().tcp_plaintext(..)`, which owns
//! the socket and the bind interface); an engine that vends none leaves a DISTRIBUTION create
//! with no address of its own, and the distribution then carries the name CloudFront's own zone
//! would give it ([`super::ComAmazonawsCloudfrontCloudfront20200531State::allocate_domain_name`])
//! — the honest answer where this emulator has nothing to dial.
//!
//! WHERE ELSE a viewer reaches the same data plane is this plane's own ADDRESSING, and is
//! reported in no modelled member: the edge resolves a viewer request by the value the
//! resource published in the `Host` a client states, and by the reserved data-plane path a
//! client that holds nothing but this emulator's own endpoint addresses it under
//! (`<host:port>/_aws/cloudfront/{id}`, [`crate::service::edge`]'s host-style and path-style
//! readings). Neither is published in place of the address above, because a published value
//! is one a client DIALS as it was given it.
//!
//! WHICH viewers an address admits over TLS, and under WHICH certificate, is the address's own
//! ([`EdgeTarget::answers_the_handshake`]): a handshake completes only for a server name the
//! address presents a certificate for, and every other name is refused in the handshake
//! itself. A connection group's certificates are its TENANTS' own — the routing endpoint is
//! only the address their domains are pointed at — so a viewer that addresses the routing
//! endpoint itself gets no TLS session there at all. A name the certificate the configuration
//! NAMES covers is served under that very certificate ([`super::presented_certificate`]),
//! because a viewer verifies the name it asked for against the certificate it is answered
//! with.
//!
//! What makes the published name REACH its distribution is that the emulator answers on it
//! wherever a request states it: the edge resolves a viewer request by the name the
//! distribution publishes in the `Host` a client states, and in the first path segment where a
//! client carries what it cannot carry in the host ([`crate::service::edge`]'s host-style and
//! path-style addressing), and the listeners here answer that name as well
//! ([`EdgeTarget::routes_host`]).
//!
//! A connection group publishes an address of its own for a second reason too: its viewers
//! address a TENANT's own domain — which is what decides which tenant is served, and a path
//! under the reserved prefix carries no domain.
//!
//! A viewer reaches either address over HTTP or over HTTPS — "viewers can use HTTP or
//! HTTPS" is what `ViewerProtocolPolicy` is about — so both are served at that one address:
//! the connection's first byte says which the client opened with, and a TLS record is handed to
//! a TLS server before the request is read ([`::service_common::in_band_tls`]) — the core's
//! own, or this address's own for a name the certificate the resource names covers, which is
//! the one case where a key reaches this service at all and it is taken off the shared
//! directory the certificate's holder published it to.
//!
//! The listener is the ADDRESS, not the data plane: everything a viewer request is answered
//! BY — resolving the distribution, the geographic restriction, the cache behaviour, the
//! cache and the origin fetch — stays in [`crate::service::edge`], which serves the same
//! request however it was addressed. So the handler here hands the request it accepts to
//! that one data plane, through the in-process transport this emulator reaches itself over,
//! addressed as the RESERVED data-plane path of the distribution it resolved
//! (`/_aws/cloudfront/{id}/{viewer-path}`): one serving path, reached from several
//! addressings — the path a request is CARRIED to the data plane under, and the path a client
//! already talking to this emulator's own endpoint addresses the edge by, which is the same
//! addressing read on whatever host the request arrives at.
//!
//! WHICH distribution that is, is the only thing the two addresses differ in
//! ([`EdgeTarget`]): a distribution's own address serves the one distribution it was opened
//! for, and a connection group's serves the tenant whose DOMAIN the viewer addressed, among
//! the tenants that group routes.
//!
//! A multi-tenant distribution gets no address of its own: it "has no traffic domain of its
//! own" — its viewers reach it through a connection group — so there is nothing to publish
//! and no listener to open for it.
//!
//! A listener's life is its resource's: the handle is held on the store under that
//! resource's id, and dropping it (the delete) closes the port and severs every connection
//! in flight on it.
//!
//! The address it answers at is recorded engine-wide as one THIS service answers at
//! ([`::service_common::published_data_planes`]) and withdrawn when the port closes. Nobody
//! can read a service off a `host:port`, so that record is what lets anything else placing a
//! request addressed there resolve it to this service, instead of reading the viewer's own
//! path as some other plane's addressing.
//!
//! # Which viewers an address admits
//!
//! These addresses are the emulator's own loopback ports, so a page the developer's browser
//! visits can send requests to them — and CORS response headers would only hide the answer
//! from that page, not stop the request arriving. Every request a BROWSER CLASSIFIED (one
//! carrying `Sec-Fetch-Site`, the browser's own unforgeable statement about the site that
//! caused it) is therefore put through the core's own browser check
//! ([`refused_before_the_edge`]) before the edge sees it, whatever its method, and one a
//! browser sent from another site is refused `403` unless the distribution this address serves
//! NAMES its origin: the origins the CORS configurations of the response headers policies its
//! cache behaviours attach carry ([`EdgeTarget::granted_origins`]), which is a statement made
//! through the CONTROL plane, where no browser reaches. A distribution that names none admits
//! none, which is the core's own default.
//!
//! A READ no browser classified is served whatever `Origin` it states, which is the one thing
//! this address does not ask the check about: the core already serves such a client when it
//! states no `Origin` either, the header alone is a value any client may state, and CloudFront
//! refuses no request for it — a response headers policy decides which `Access-Control-*`
//! headers an answer carries and gates nothing ([`refused_before_the_edge`] states it in full).
//!
//! That grant is written to make a response headers policy's headers right, so the fact that
//! it also decides which pages this port answers is ANNOUNCED where the operator of this
//! emulator sees it: a warning naming the distribution, the address and the origin, once per
//! address and origin ([`EdgeTarget::announce`]).

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ::bytes::Bytes;
use ::emulator_server::{listener_caps, ListenerConn, TlsUpgrader};
use ::http_body_util::{BodyExt as _, Full, Limited};
use ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory;
use ::service_common::in_band_tls::{AnsweredBy, Prefixed};
use ::smithy_server_runtime::EmbeddedEmulator;
use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use ::tokio::sync::{OwnedSemaphorePermit, Semaphore};
use aws_smithy_runtime_api::client::http::HttpConnector;
use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;

use super::SERVICE_ENDPOINT;
// The one reading of whether the bytes a viewer sent are an HTTP request message at all, and of
// what the edge answers bytes that are not.
use crate::service::edge::viewer_framing;

/// How many viewer request BODIES this service reads at once, across every distribution's
/// edge listener: the core's own HTTP in-flight cap, one permit per request, taken before a
/// byte of a body is read and released when the answer is written.
///
/// What one in-flight request may buffer is capped by [`body_ceiling`], so what the bodies
/// in flight hold at once is this count times that ceiling — the product the core's own
/// HTTP listeners bound, rather than the connection count (or the number of distributions)
/// times it. ONE semaphore for the whole service, because a caller chooses how many
/// distributions exist and each one would otherwise raise the peak again. A request that
/// finds no permit is shed, which is what the core's own HTTP listener answers such a
/// request.
fn in_flight() -> Arc<Semaphore> {
    static IN_FLIGHT: OnceLock<Arc<Semaphore>> = OnceLock::new();
    Arc::clone(IN_FLIGHT.get_or_init(|| Arc::new(Semaphore::new(listener_caps::MAX_HTTP_INFLIGHT))))
}

/// The reserved path a viewer request is handed to the data plane under, ahead of the
/// distribution's id: `/_aws/cloudfront/{id}/{viewer-path}`.
///
/// The segments are [`crate::service::edge`]'s own prefixed path-style addressing, which
/// that module reads on whatever host a request arrives at — so the request this listener
/// forwards resolves to exactly the distribution it was opened for, whatever the viewer
/// path spells.
const EDGE_PATH_PREFIX: &str = "/_aws/cloudfront";

/// The headers the forwarded leg does not copy from the viewer's request.
///
/// `Host` is the listener's own address, which the forwarded request replaces with this
/// service's endpoint (the data plane resolves the distribution from the reserved path
/// instead), and the two framing headers describe a body this leg re-frames itself.
///
/// The BROWSER-SET headers are not copied either, and for a different reason: they are the
/// browser's own classification of the request it sent to THIS address, which is where that
/// classification is read and the request admitted or refused
/// ([`refused_before_the_edge`]). The leg below is this emulator calling itself, not a
/// browser calling anything, and a leg carrying them is one the emulator's own front door
/// refuses as a cross-site browser request — for a viewer request this address has already
/// admitted. The one value the data plane still needs, the viewer's `Origin`, travels under a
/// reserved name of this emulator's own instead
/// ([`crate::service::edge::response_headers::VIEWER_ORIGIN`]).
const HEADERS_NOT_FORWARDED: [&str; 10] = [
    "host",
    "content-length",
    "transfer-encoding",
    VIEWER_ORIGIN_HEADER,
    "origin",
    "sec-fetch-site",
    "sec-fetch-mode",
    "sec-fetch-dest",
    VIEWER_JA3_HEADER,
    VIEWER_JA4_HEADER,
];

/// The reserved name the viewer's `Origin` is forwarded under, stated once by the module that
/// reads it.
const VIEWER_ORIGIN_HEADER: &str = crate::service::edge::response_headers::VIEWER_ORIGIN;

/// The reserved names the viewer's own TLS fingerprints are forwarded under, stated once by
/// the module that reads them: a value a VIEWER sent under either name is not forwarded
/// (they are in [`HEADERS_NOT_FORWARDED`] above), so the only values the data plane reads
/// there are the ones this address computed from the handshake it terminated.
const VIEWER_JA3_HEADER: &str = crate::service::web_acl::VIEWER_JA3_FINGERPRINT;
const VIEWER_JA4_HEADER: &str = crate::service::web_acl::VIEWER_JA4_FINGERPRINT;

/// WHICH distribution a viewer request this address accepted is served from — the one
/// thing the two addresses of this service differ in.
///
/// A DISTRIBUTION's own edge domain serves exactly the distribution it was opened for,
/// whatever the viewer addressed it as ([`ServedDistribution`]). A CONNECTION GROUP's
/// routing endpoint serves the tenants routed through that group, and a viewer reaches one
/// of them by the DOMAIN it addressed — "the routing endpoint (also known as the DNS name)
/// that is assigned to the connection group" is the address a tenant's own domain is
/// pointed at — so the request is resolved against this service's own records
/// ([`ServedConnectionGroup`]). Everything else about serving the request is the data
/// plane's and is shared.
trait EdgeTarget: Send + Sync + 'static {
    /// The distribution whose data plane serves a request addressed to `host`, or `None`
    /// when this address serves none for it — a listener whose resource has not been minted
    /// yet, or a host this address routes to no tenant.
    fn distribution_of(&self, host: Option<&str>) -> Option<String>;

    /// Whether `host` is a name this address ROUTES, beside the addresses of the interface
    /// it is bound on ([`host_allowed`]): a connection group's viewers address the TENANT's
    /// domain, which is a name this service holds a record for rather than an address of
    /// this machine.
    fn routes_host(&self, host: &str) -> bool;

    /// Whether this address presents a certificate for `server_name` — the name a viewer's
    /// TLS hello asked for, `None` when it asked for none.
    ///
    /// The edge terminates a viewer's TLS under a certificate for the name that viewer asked
    /// for, so this decides which handshakes complete at all: a name no certificate of this
    /// address covers is refused during the handshake
    /// ([`::service_common::in_band_tls::negotiated_scheme_answering`]) and the
    /// connection carries no HTTP. It says nothing about the `http://` half of the address,
    /// where no certificate is presented and no name is asked for.
    fn presents_a_certificate_for(&self, server_name: Option<&str>) -> bool;

    /// The ARN of the certificate this address PRESENTS for the server name `server_name` — the
    /// one the resource reached under that name names — or `None` for a resource that names
    /// none.
    ///
    /// A certificate is another service's resource, so the ARN is all this service's own
    /// records hold of it; the material a handshake needs is read from the shared directory the
    /// holding service publishes it to ([`Self::key_material`]).
    fn presented_certificate_arn(&self, server_name: &str) -> Option<String>;

    /// The shared directory the serving material of the account's certificates lives in
    /// ([`super::presented_certificate`]), as the create that opened this listener took it off
    /// the engine.
    fn key_material(&self) -> &::engine::ServiceState<CertificateKeyMaterialDirectory>;

    /// WHOSE TLS server answers a viewer's handshake asking for `server_name`, and under which
    /// certificate.
    ///
    /// The composition of the two readings above, stated ONCE so a distribution's own address
    /// and a connection group's routing endpoint cannot differ in it:
    ///
    /// * a name this address presents no certificate for at all is refused in the handshake
    ///   ([`Self::presents_a_certificate_for`]), so the connection carries no HTTP;
    /// * a name covered by the certificate this address NAMES, whose serving material the
    ///   holding service has published, is answered HERE under that certificate — a viewer
    ///   verifies the name it asked for against the certificate it is answered with, so an
    ///   alternate domain name is served only when the certificate the configuration named is
    ///   the one presented;
    /// * every other admitted name — the addresses of the interface the listener is bound on, a
    ///   client that asks for no name, and a certificate this emulator holds no material for —
    ///   is answered by the core's own TLS server under the emulator's own certificate, exactly
    ///   as every address of this service was answered before.
    fn answers_the_handshake(&self, server_name: Option<&str>) -> AnsweredBy {
        if !self.presents_a_certificate_for(server_name) {
            return AnsweredBy::NoCertificate;
        }
        let presented = server_name
            .and_then(|name| self.presented_certificate_arn(name).map(|arn| (name, arn)))
            .and_then(|(name, arn)| {
                super::presented_certificate::presented_material(self.key_material(), &arn, name)
            })
            .as_ref()
            .and_then(super::presented_certificate::presenting);
        match presented {
            Some(config) => AnsweredBy::ThisAddress(config),
            None => AnsweredBy::TheCore,
        }
    }

    /// This service's own records, which is where everything this address decides is read
    /// from.
    fn records(&self) -> &::engine::ServiceState<super::ComAmazonawsCloudfrontCloudfront20200531State>;

    /// The `host:port` this address answers on, once the create that opened it has bound the
    /// listener — which is what the announcement below names the address by.
    fn address(&self) -> Option<String>;

    /// The cross-origin grants this address has ANNOUNCED already, so each is announced once
    /// rather than per request ([`Self::announce`]).
    fn announced(&self) -> &Mutex<BTreeSet<String>>;

    /// The browser origins this address admits a browser-classified request from: the
    /// origins the distribution it resolves to GRANTS in the CORS configuration of the
    /// response headers policies its cache behaviours attach
    /// ([`super::ComAmazonawsCloudfrontCloudfront20200531State::cors_granted_origins`]).
    ///
    /// A distribution that grants none — one with no CORS configuration at all — admits
    /// none, which is the default this address carries otherwise
    /// ([`refused_before_the_edge`]). A read no browser classified is admitted whatever this
    /// answers, so this is not read for one at all.
    ///
    /// At most [`MAX_CORS_ORIGINS_READ_PER_REQUEST`] of them are read, so what one viewer
    /// request costs here is bounded whatever a configuration holds.
    fn granted_origins(&self, host: Option<&str>) -> Vec<String> {
        let Some(distribution) = self.distribution_of(host) else {
            return Vec::new();
        };
        let granted = self
            .records()
            .lock()
            .cors_granted_origins(&distribution, MAX_CORS_ORIGINS_READ_PER_REQUEST);
        self.announce(&distribution, &granted);
        granted
    }

    /// Say, where the operator of this emulator sees it, that this address now serves a
    /// browser request from an origin that is not its own.
    ///
    /// A distribution's CORS configuration is written to make a policy's headers right; that
    /// it also decides which pages this loopback address answers is a consequence worth
    /// stating, so the grant is announced ONCE per address and origin, naming the
    /// distribution, the address and the origin. The record is bounded by
    /// [`MAX_CORS_ORIGINS_READ_PER_REQUEST`], the same bound the read above carries, and the
    /// announcement stops when it is full; nothing about which requests are admitted depends
    /// on it.
    fn announce(&self, distribution: &str, granted: &[String]) {
        if granted.is_empty() {
            return;
        }
        let mut announced = self
            .announced()
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        for origin in granted {
            if announced.len() >= MAX_CORS_ORIGINS_READ_PER_REQUEST
                || !announced.insert(origin.clone())
            {
                continue;
            }
            ::tracing::warn!(
                distribution = %distribution,
                address = %self.address().unwrap_or_default(),
                origin = %origin,
                "this distribution's response headers policy names this origin, so this \
                 address serves a browser request a page of that origin sends; every other \
                 site is refused"
            );
        }
    }
}

/// The most origins the admission above reads out of one distribution's configuration for one
/// viewer request, stated once by the module that states the admission rule
/// ([`crate::service::edge::viewer_admission::MAX_GRANTED_ORIGINS_READ_PER_REQUEST`], whose
/// docs carry what it is derived from): both addresses of this plane cost one viewer request
/// the same.
const MAX_CORS_ORIGINS_READ_PER_REQUEST: usize =
    crate::service::edge::viewer_admission::MAX_GRANTED_ORIGINS_READ_PER_REQUEST;

/// The target of a DISTRIBUTION's own edge address: the one distribution the create that
/// opened the listener minted, whatever host the viewer addressed it by.
struct ServedDistribution {
    /// Published to the handler once the create that opened the listener has minted the id.
    /// A request that arrives before then is answered as a request for no distribution.
    distribution: Arc<OnceLock<String>>,
    /// The `host:port` this address answers on, published once the listener is bound.
    address: Arc<OnceLock<String>>,
    /// This service's own records, read for what the distribution this address serves
    /// GRANTS ([`EdgeTarget::granted_origins`]). Read, never written.
    state: ::engine::ServiceState<super::ComAmazonawsCloudfrontCloudfront20200531State>,
    /// The serving material of the account's certificates, read for the certificate this
    /// distribution's `ViewerCertificate` names ([`EdgeTarget::answers_the_handshake`]).
    key_material: ::engine::ServiceState<CertificateKeyMaterialDirectory>,
    /// The grants already announced ([`EdgeTarget::announce`]).
    announced: Mutex<BTreeSet<String>>,
}

impl EdgeTarget for ServedDistribution {
    fn distribution_of(&self, _host: Option<&str>) -> Option<String> {
        self.distribution.get().cloned()
    }

    /// A viewer reaches this address by DIALLING it, and the name it states while doing so is
    /// the name the distribution PUBLISHED: `Distribution$DomainName` is a domain name, so a
    /// client handed one dials an address of this emulator and carries that name as the host it
    /// addressed. The hosts this address serves are therefore the addresses of the interface it
    /// is bound on ([`host_allowed`]) and the names the distribution it was opened for is
    /// served on — its published domain name and the alternate domain names its `Aliases`
    /// carry, read through the ONE rule the data plane resolves a host by
    /// ([`crate::service::edge::serves_host`]).
    fn routes_host(&self, host: &str) -> bool {
        let Some(id) = self.distribution.get() else {
            return false;
        };
        let store = self.state.lock();
        store
            .distributions
            .get(id)
            .is_some_and(|distribution| crate::service::edge::serves_host(distribution, host))
    }

    /// A distribution's own address is reached under the names that distribution is SERVED
    /// on — the name CloudFront assigned it, in CloudFront's own zone, and the alternate
    /// domain names its `ViewerCertificate` names, read through the one rule the data plane
    /// resolves a host by ([`Self::routes_host`]) — plus the addresses of the interface the
    /// listener is bound on ([`host_allowed`]), which this emulator's own certificate covers.
    ///
    /// A client that asks for NO name is served: it is answered under the certificate of the
    /// address it dialled, as a client that dials an address rather than a name is.
    ///
    /// Every other name is refused in the handshake, which is what a viewer that points its
    /// own domain at a distribution without naming it among the distribution's alternate
    /// domain names gets: no certificate covers that name, so there is no session.
    fn presents_a_certificate_for(&self, server_name: Option<&str>) -> bool {
        server_name.is_none_or(|name| {
            host_allowed(::service_common::data_plane_addressing::host_only(name))
                || self.routes_host(name)
        })
    }

    /// The certificate a distribution's own address presents is the one its own
    /// `ViewerCertificate` names — "the Amazon Resource Name (ARN) of the ACM certificate" it
    /// serves its alternate domain names under — whatever name the viewer asked for: ONE
    /// distribution is served here, so there is one configuration to read it from.
    fn presented_certificate_arn(&self, _server_name: &str) -> Option<String> {
        let id = self.distribution.get()?;
        let store = self.state.lock();
        store
            .distributions
            .get(id)?
            .config
            .viewer_certificate
            .as_ref()?
            .acm_certificate_arn
            .as_ref()
            .map(|arn| arn.trim().to_string())
            .filter(|arn| !arn.is_empty())
    }

    fn key_material(&self) -> &::engine::ServiceState<CertificateKeyMaterialDirectory> {
        &self.key_material
    }

    fn records(
        &self,
    ) -> &::engine::ServiceState<super::ComAmazonawsCloudfrontCloudfront20200531State> {
        &self.state
    }

    fn address(&self) -> Option<String> {
        self.address.get().cloned()
    }

    fn announced(&self) -> &Mutex<BTreeSet<String>> {
        &self.announced
    }
}

/// The target of a CONNECTION GROUP's routing endpoint: the distribution of the tenant
/// whose domain the viewer addressed, among the tenants this group routes.
///
/// The store is read, never written: resolving a viewer request changes nothing a later
/// caller sees.
struct ServedConnectionGroup {
    /// Published to the handler once the create that opened the listener has minted the
    /// group's id, exactly as [`ServedDistribution`]'s is.
    group: Arc<OnceLock<String>>,
    /// The `host:port` this address answers on, published once the listener is bound.
    address: Arc<OnceLock<String>>,
    /// This service's own records, the single source of truth for which tenant a domain is
    /// routed to.
    state: ::engine::ServiceState<super::ComAmazonawsCloudfrontCloudfront20200531State>,
    /// The serving material of the account's certificates, read for the certificate the tenant
    /// a viewer's domain reaches names ([`EdgeTarget::answers_the_handshake`]).
    key_material: ::engine::ServiceState<CertificateKeyMaterialDirectory>,
    /// The grants already announced ([`EdgeTarget::announce`]).
    announced: Mutex<BTreeSet<String>>,
}

impl ServedConnectionGroup {
    /// `read` applied to the tenant this group routes `name` to, or `None` for a name it
    /// routes nowhere: the ONE lookup both the handshake and the request served afterwards go
    /// through ([`super::edge_server_name::routed_tenant`], where the rule is stated).
    ///
    /// The record is read under the lock and only what the caller asks for leaves it, so a
    /// viewer request copies no more of a tenant than it needs.
    fn with_routed_tenant<Read, Answer>(&self, name: &str, read: Read) -> Option<Answer>
    where
        Read: FnOnce(&super::StoredDistributionTenant) -> Answer,
    {
        let group = self.group.get()?;
        let store = self.state.lock();
        super::edge_server_name::routed_tenant(&store, group, name).map(read)
    }
}

impl EdgeTarget for ServedConnectionGroup {
    /// The distribution of the tenant `host` names: the tenant this group routes that domain
    /// to ([`Self::with_routed_tenant`], which answers only for a domain CloudFront can
    /// already serve and only for a tenant of THIS group), provided its own `Enabled` says it
    /// serves traffic — "whether the distribution tenant is enabled".
    ///
    /// `None` for every other host, so one group's address never serves another group's
    /// tenant and a disabled tenant serves nothing.
    fn distribution_of(&self, host: Option<&str>) -> Option<String> {
        self.with_routed_tenant(host?, |tenant| {
            tenant.enabled.then(|| tenant.distribution_id.clone())
        })
        .flatten()
    }

    fn routes_host(&self, host: &str) -> bool {
        self.distribution_of(Some(host)).is_some()
    }

    /// The certificates a connection group's routing endpoint serves are the TENANTS' own:
    /// each tenant brings the domain its viewers reach it at and the certificate that domain
    /// is served under, and the routing endpoint is only the address those domains are
    /// pointed at. So the names covered here are the domains of the tenants this group
    /// routes, and nothing else — a viewer that asks for the routing endpoint itself, for a
    /// domain this group routes nowhere, or for no name at all, asks for a name no
    /// certificate here covers.
    ///
    /// Whether the tenant currently SERVES traffic is not part of it: `Enabled` is "whether
    /// the distribution tenant is enabled", which decides what the request is answered,
    /// while the certificate covers the domain either way.
    fn presents_a_certificate_for(&self, server_name: Option<&str>) -> bool {
        server_name.is_some_and(|name| self.with_routed_tenant(name, |_tenant| ()).is_some())
    }

    /// The certificate a routing endpoint presents for a tenant's domain is the TENANT's own:
    /// `Customizations$Certificate` is "the Certificate Manager (ACM) certificate" the tenant
    /// overrides its distribution's with, so it is read off the tenant the viewer's domain
    /// reaches — through the one lookup the handshake and the request served afterwards share.
    ///
    /// A tenant whose customizations name no certificate names none here: the CloudFront
    /// managed certificate a tenant may request instead is this service's own record, which no
    /// shared material directory holds a key for.
    fn presented_certificate_arn(&self, server_name: &str) -> Option<String> {
        self.with_routed_tenant(server_name, |tenant| {
            tenant
                .customization_certificate_arn()
                .map(|arn| arn.trim().to_string())
                .filter(|arn| !arn.is_empty())
        })
        .flatten()
    }

    fn key_material(&self) -> &::engine::ServiceState<CertificateKeyMaterialDirectory> {
        &self.key_material
    }

    fn records(
        &self,
    ) -> &::engine::ServiceState<super::ComAmazonawsCloudfrontCloudfront20200531State> {
        &self.state
    }

    fn address(&self) -> Option<String> {
        self.address.get().cloned()
    }

    fn announced(&self) -> &Mutex<BTreeSet<String>> {
        &self.announced
    }
}

/// One address of this service: the `host:port` it answers on, the resource it was opened
/// for, and the handle that keeps the port open.
///
/// Dropping it closes the port, so the record is held for exactly as long as the resource
/// it belongs to.
pub struct EdgeEndpoint {
    /// The `host:port` of the listener itself, which an in-process client dials.
    authority: String,
    /// The resource this listener serves, published to the handler once the create that
    /// opened the listener has minted its id.
    resource: Arc<OnceLock<String>>,
    /// The engine-wide record that THIS service answers at [`Self::authority`], held so the
    /// record is withdrawn when the port closes ([`Drop`]).
    published: Option<::service_common::published_data_planes::PublishedPlanes>,
    /// The listener itself. Never read: it is held because dropping it closes the port.
    _listener: ::emulator_server::ResourceListener,
}

/// The record of this address goes with the port: a listener that is closed answers nothing,
/// so nothing may route a request addressed there to this service any more.
impl Drop for EdgeEndpoint {
    fn drop(&mut self) {
        if let Some(published) = &self.published {
            published.withdraw(&self.authority);
        }
    }
}

impl std::fmt::Debug for EdgeEndpoint {
    /// Everything about this record that is not a live socket: the address it answers on
    /// and the resource it serves. `ResourceListener` is not `Debug`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EdgeEndpoint")
            .field("authority", &self.authority)
            .field("resource", &self.resource.get())
            .finish()
    }
}

impl EdgeEndpoint {
    /// The `host:port` the LISTENER this address opened answers on, which is the value the
    /// resource it was opened for PUBLISHES: a distribution's `DomainName`, a connection
    /// group's `RoutingEndpoint` — the one address a client of this emulator dials as given.
    ///
    /// A published value is a HOST and nothing else, so this is the whole of it: no scheme and
    /// no URI path, which a client handed an address would have to take apart before dialling.
    /// WHERE ELSE the same data plane is reached — the published value stated as a `Host` on
    /// this emulator's own endpoint, and the reserved data-plane path beneath it — is this
    /// plane's addressing ([`crate::service::edge`]) and is published in place of nothing.
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// Bind this listener to the resource it was opened for, once the create that opened it
    /// has minted the id. Called once; a second call changes nothing.
    pub fn serves(&self, resource_id: &str) {
        let _ = self.resource.set(resource_id.to_string());
    }
}

/// The ADDRESS of its own the distribution one create mints is DIALLED at, and PUBLISHES as
/// its `DomainName` — `None` on an engine that vends no listeners, where this emulator has no
/// address to give it and the caller falls back to the name CloudFront's own zone would carry.
///
/// `Distribution$DomainName` is "the distribution's CloudFront domain name. For example:
/// d111111abcdef8.cloudfront.net" — the value a client DIALS: it composes
/// `https://<DomainName>/<object>` from it, points a DNS record at it, hands it to a TLS client
/// as the name to present. A name in CloudFront's own zone resolves to nothing on the machine
/// this emulator runs on, so what is published is the address this emulator really answers that
/// distribution's edge on ([`EdgeEndpoint::authority`]) — a bare `host:port` a client dials as
/// given, with no scheme and no URI path in it. The edge serves the published value wherever a
/// request states it as the host it addressed as well ([`EdgeTarget::routes_host`]).
///
/// The ONE reading every create of a distribution follows, so `CreateDistribution`,
/// `CreateDistributionWithTags` and `CopyDistribution` open one address apiece under one
/// rule.
pub async fn opened_edge_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Option<EdgeEndpoint> {
    open_edge_endpoint(engine, ctx.callback().clone()).await
}

/// Open the listener one distribution's edge is served on, and report the address it
/// answers at — or `None` when this engine vends no listeners, in which case the caller
/// falls back to the name CloudFront's own zone would carry.
///
/// `callback` is the handle into the emulator this request is running within
/// (`ctx.callback()`), which is how a request the listener accepts reaches the data plane:
/// the listener is not a second emulator, it is a second ADDRESS of this one.
async fn open_edge_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: EmbeddedEmulator,
) -> Option<EdgeEndpoint> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let resource: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let address: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let target = ServedDistribution {
        distribution: Arc::clone(&resource),
        address: Arc::clone(&address),
        state: shared.state(),
        key_material: shared.state(),
        announced: Mutex::new(BTreeSet::new()),
    };
    open(shared, callback, resource, address, Arc::new(target)).await
}

/// Open the listener one CONNECTION GROUP's routing endpoint is served on, and report the
/// address it answers at — or `None` on an engine that vends no listeners, exactly as
/// [`open_edge_endpoint`] answers for a distribution.
///
/// The address serves the tenants this group routes: a viewer dials it with the TENANT's
/// own domain as the host it addressed, and the request is served from the distribution
/// that tenant belongs to ([`ServedConnectionGroup`]).
///
/// This address is WHERE this emulator answers that group's tenants; the group publishes it in
/// no member of its own, because `RoutingEndpoint` carries the DNS name assigned to the group
/// (`published_routing_endpoint`) and a viewer reaches a tenant by the DOMAIN it addressed.
pub async fn open_connection_group_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: EmbeddedEmulator,
) -> Option<EdgeEndpoint> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let resource: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let address: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let target = ServedConnectionGroup {
        group: Arc::clone(&resource),
        address: Arc::clone(&address),
        state: shared.state(),
        key_material: shared.state(),
        announced: Mutex::new(BTreeSet::new()),
    };
    open(shared, callback, resource, address, Arc::new(target)).await
}

/// Open one address of this service, serving `target`: the ONE place a listener of this
/// module is bound, so a distribution's edge domain and a connection group's routing
/// endpoint are opened, bounded and torn down alike.
async fn open(
    shared: &::engine::InMemoryEngine,
    callback: EmbeddedEmulator,
    resource: Arc<OnceLock<String>>,
    address: Arc<OnceLock<String>>,
    target: Arc<dyn EdgeTarget>,
) -> Option<EdgeEndpoint> {
    let listeners = shared.listeners();
    let handler = EdgeFrontDoor {
        target,
        callback,
        // The core's own TLS server, lent to this plaintext listener so the `https://`
        // half of the address is terminated by the core rather than here. A listener
        // this emulator could prepare none for serves the `http://` half alone.
        upgrader: listeners.tls_upgrader().ok(),
    };
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one
    // built with no IO driver, which is what a host that drives this emulator in process
    // may hand a request — leaves this create without an address of its own instead of
    // taking the request down with it: the join answers `Err`, this answers `None`, and the
    // caller falls back to the name CloudFront's own zone would carry.
    // Opened through the tree's ONE native-handler type
    // (`service_common::native_plane::open_tcp_plaintext`), so the connection-serving stack
    // the core builds around a handler is compiled once for the whole workspace.
    let opened = ::tokio::spawn(async move {
        ::service_common::native_plane::open_tcp_plaintext(
            &listeners,
            ::std::sync::Arc::new(handler),
        )
        .await
        .ok()
    })
    .await;
    let listener = opened.ok().flatten()?;
    let authority = ::service_common::data_plane_addressing::listener_authority(&listener);
    // An address nobody can read the service off — it is a `host:port`, not an endpoint
    // hostname — so the one record of WHICH service answers there is the engine-wide one,
    // written here and withdrawn when the port closes. Whatever has to place a request
    // addressed at this address reads it back rather than guessing from the path.
    let published = ::service_common::published_data_planes::PublishedPlanes::of(shared);
    if let Some(published) = &published {
        published.publish(&authority, crate::ROUTE_KEY);
    }
    // The handler now knows the address it answers on, which is what it names this address by
    // when it announces a cross-origin grant ([`EdgeTarget::announce`]).
    let _ = address.set(authority.clone());
    Some(EdgeEndpoint {
        authority,
        resource,
        published,
        _listener: listener,
    })
}

/// Serves one address of this service: it hands every request it accepts to this service's
/// own data plane, over the in-process transport, and answers with what that data plane
/// answered.
struct EdgeFrontDoor {
    target: Arc<dyn EdgeTarget>,
    callback: EmbeddedEmulator,
    upgrader: Option<TlsUpgrader>,
}

impl ::emulator_server::NativeHandler for EdgeFrontDoor {
    /// One call per accepted connection. The handles are cloned into the connection's own
    /// future, which is what the core's `'static` handler contract asks for.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let target = Arc::clone(&self.target);
        let callback = self.callback.clone();
        let upgrader = self.upgrader.clone();
        Box::pin(serve_connection(target, callback, upgrader, conn))
    }
}

/// Speak HTTP/1.1 on one accepted connection until the viewer closes it, answering each
/// request from this service's own data plane.
///
/// The encryption is negotiated in band first ([`::service_common::in_band_tls`]), so one
/// address serves the `http://` and the `https://` a viewer may dial — and the `https://`
/// only for a server name this address presents a certificate for, under whichever TLS server
/// presents it ([`EdgeTarget::answers_the_handshake`]), every other name being refused in the
/// handshake. HTTP/1.1 only, as
/// the emulator's own front door offers: every request is fully buffered, so nothing
/// relies on HTTP/2 streaming. The header-read deadline and the body ceiling are the
/// core's, so a viewer that dribbles a request line or sends more than one connection may
/// carry cannot hold the connection permit the core issued for it.
async fn serve_connection(
    target: Arc<dyn EdgeTarget>,
    callback: EmbeddedEmulator,
    upgrader: Option<TlsUpgrader>,
    conn: ListenerConn,
) {
    // WHICH half of this one address the viewer dialled is read here and nowhere else: the
    // connection is all that says so, and the data plane is told through the scheme of the
    // request it is handed ([`forwarded`]), which is where the edge reads the viewer's
    // scheme from.
    let Some(negotiated) =
        ::service_common::in_band_tls::negotiated_scheme_answering(conn, upgrader, {
            // WHICH server names this address presents a certificate for, and WHOSE TLS
            // server presents it, is the address's own
            // ([`EdgeTarget::answers_the_handshake`]); the handshake refusal for every other
            // name is the shared reading's.
            let named = Arc::clone(&target);
            move |server_name| named.answers_the_handshake(server_name)
        })
        .await
    else {
        return;
    };
    let ::service_common::in_band_tls::Negotiated {
        conn,
        encrypted,
        fingerprints,
    } = negotiated;
    // The MESSAGE before the request: a viewer that wrote no readable HTTP request is answered
    // by the EDGE here, so its refusal carries the edge's own headers rather than the HTTP
    // server's canned reply, and everything readable is handed to that server with every byte
    // read here replayed.
    let Some(conn) = framed(conn).await else {
        return;
    };
    let io = ::hyper_util::rt::TokioIo::new(conn);
    let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
        let target = Arc::clone(&target);
        let callback = callback.clone();
        let fingerprints = fingerprints.clone();
        async move {
            // A panic anywhere behind this address — in the dispatch machinery or in the
            // handler of the operation the forwarded leg reaches — is CONTAINED here and
            // answered as the protocol-shaped internal failure, exactly as the endpoint a
            // control call arrives on answers the same request: one viewer cannot take the
            // connection, the listener or the process down with it, and the next request is
            // served normally.
            let facts = ::emulator_server::RequestFacts::from_request(&request);
            Ok::<_, ::std::convert::Infallible>(
                ::emulator_server::contain_panics(
                    facts,
                    answer(target, callback, request, encrypted, fingerprints),
                )
                .await,
            )
        }
    });
    if let Err(error) = ::hyper::server::conn::http1::Builder::new()
        .timer(::hyper_util::rt::TokioTimer::new())
        .header_read_timeout(request_deadline())
        // The names of the response headers are written in the CANONICAL HTTP form —
        // `Location`, `Content-Type`, `X-Cache`, `X-Amz-Cf-Id` — which is the form a viewer
        // reads off the wire from CloudFront itself. A name is case-insensitive (RFC 9110),
        // so this changes no header's meaning; what it changes is the bytes a client that
        // reads the names AS SENT sees, and an answer whose `Location` arrived spelled
        // `location` is one such a client finds no redirect target in.
        .title_case_headers(true)
        .serve_connection(io, service)
        .await
    {
        // A connection the viewer dropped, or a request this emulator could not frame, ends
        // here and takes nothing else with it: the next connection is served normally.
        ::tracing::debug!(%error, "a connection to an address of this service ended before its response");
    }
}

/// The first request head on `conn`, read before the HTTP server speaks on the connection, so
/// a viewer MESSAGE this address cannot read as an HTTP request is answered by the EDGE itself
/// — and the connection is handed on with every byte read here replayed
/// ([`Prefixed`]), so the server reads the stream exactly as the viewer wrote it.
///
/// WHY this is read here at all: the answer an HTTP server makes for a request it could not
/// parse is the server's own canned reply, carrying none of the headers this edge puts on an
/// answer it generated — and a client cannot then tell an EDGE refusal from an origin's. So the
/// bytes are read, judged by the one reading of what a viewer message is
/// ([`crate::service::edge::viewer_framing`]), and bytes that are no request message at all are
/// answered here with this address's own answer ([`generated`], which names the edge).
///
/// Everything else is handed to the server: a readable head, a head past the bytes this reading
/// accumulates, and a client that sent no whole head at all — in the last case the server reads
/// the same end of stream this did and ends the connection as it did before.
///
/// `None` where the connection carries nothing more to serve: the viewer was answered here, the
/// read failed, or no head arrived within one request deadline — the bound the server's own
/// header read applies to the same connection, applied once rather than twice.
async fn framed(mut conn: ListenerConn) -> Option<ListenerConn> {
    let mut read: Vec<u8> = Vec::new();
    let mut taken = [0u8; HEAD_READ_CHUNK];
    let deadline = ::tokio::time::Instant::now() + request_deadline();
    while read.len() < viewer_framing::MAX_HEAD_BYTES {
        match viewer_framing::read(&read) {
            viewer_framing::Head::Unreadable => {
                answered(
                    &mut conn,
                    viewer_framing::UNREADABLE_STATUS,
                    viewer_framing::UNREADABLE_MESSAGE,
                )
                .await;
                return None;
            }
            viewer_framing::Head::Served => break,
            viewer_framing::Head::Partial => {}
        }
        match ::tokio::time::timeout_at(deadline, conn.read(&mut taken)).await {
            // The viewer has nothing more to say: the server behind this address reads the same
            // end of stream and ends the connection.
            Ok(Ok(0)) => break,
            Ok(Ok(count)) => read.extend_from_slice(&taken[..count]),
            // The connection failed, or no whole head arrived within the request deadline:
            // there is nothing to serve on it either way.
            Ok(Err(_)) | Err(_) => return None,
        }
    }
    Some(Box::new(Prefixed::new(read, conn)))
}

/// How many bytes of a viewer's request head are taken off the connection at a time while it is
/// being read.
const HEAD_READ_CHUNK: usize = 4_096;

/// Write one answer of this address's own straight onto `conn` and end the connection with it.
///
/// For an answer made BEFORE any request has been framed on the connection, where no HTTP server
/// is speaking on it yet: the status line, the fields the answer carries ([`generated`], so the
/// headers are the same ones every other answer of this address carries), the length of its body
/// and the `close` "a server that does not support persistent connections MUST send ... in every
/// response" (RFC 9112 §9.6) — this connection carries nothing after this answer.
///
/// Then the close is STATED and what the viewer still has to say is CONSUMED
/// ([`stated_and_drained`]): a socket closed over bytes the peer sent and this end never read is
/// RESET, and a reset discards the answer that was already written to the peer.
async fn answered(conn: &mut ListenerConn, status: u16, message: &str) {
    let answer = generated(status, message);
    let reason = ::http::StatusCode::from_u16(status)
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or_default();
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    for (name, value) in answer.headers() {
        // A field value that is not readable text is no field line a viewer can read, so it is
        // left out rather than written as bytes that would end the head early.
        if let Ok(value) = value.to_str() {
            head.push_str(&field_name(name.as_str()));
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
    }
    head.push_str(&format!(
        "{}: {}\r\n{}: {}\r\n\r\n",
        field_name(CONTENT_LENGTH),
        message.len(),
        field_name(CONNECTION),
        CLOSE
    ));
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(message.as_bytes());
    if let Err(error) = conn.write_all(&bytes).await {
        ::tracing::debug!(%error, "a viewer connection ended before its answer could be written");
    }
    stated_and_drained(conn).await;
}

/// The field whose value frames the body of an answer written here.
const CONTENT_LENGTH: &str = "content-length";

/// The field a server states it will not go on with the connection in, and the option it states
/// there (RFC 9112 §9.6).
const CONNECTION: &str = "connection";
const CLOSE: &str = "close";

/// One response field name in the CANONICAL HTTP form — `Content-Type`, `Server`,
/// `Content-Length` — which is the form a viewer reads off the wire from CloudFront itself and
/// the form the HTTP server behind this address writes on every other answer
/// (`title_case_headers`). A name is case-insensitive (RFC 9110), so this changes no field's
/// meaning; what it changes is the bytes a client that reads the names AS SENT sees.
fn field_name(name: &str) -> String {
    let mut cased = String::with_capacity(name.len());
    let mut at_start = true;
    for character in name.chars() {
        cased.push(if at_start {
            character.to_ascii_uppercase()
        } else {
            character
        });
        at_start = character == '-';
    }
    cased
}

/// STATE the close on a connection this address has answered and then CONSUME what the viewer
/// still writes on it, so the socket is finally closed with nothing unread in it.
///
/// Both halves matter: the write half is shut down, which is the end of stream the viewer reads
/// behind its answer; and the bytes the viewer had already sent — the body behind a head that was
/// no request, the next request it pipelined — are read and discarded until the viewer closes its
/// own half, because closing a socket over unread bytes RESETS the connection and a reset
/// discards the answer already written to the peer.
///
/// The wait is bounded by the longest the TRANSPORT keeps a connection at all, which is the bound
/// this address is already held to rather than one chosen here.
async fn stated_and_drained(conn: &mut ListenerConn) {
    let _ = conn.flush().await;
    let _ = conn.shutdown().await;
    let mut discarded = [0u8; HEAD_READ_CHUNK];
    let deadline = ::tokio::time::Instant::now()
        + Duration::from_secs(listener_caps::IDLE_TIMEOUT_SECS);
    loop {
        match ::tokio::time::timeout_at(deadline, conn.read(&mut discarded)).await {
            // The viewer closed its own half, the connection failed, or the transport's own
            // bound passed: there is nothing more to read on it either way.
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
            Ok(Ok(_)) => {}
        }
    }
}

/// How long one viewer request may take, from its first header byte to the answer: the
/// core's own HTTP request deadline, so this address bounds a request exactly as the core's
/// HTTP listeners do.
fn request_deadline() -> Duration {
    Duration::from_secs(listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// How many bytes of one viewer request this address reads: the core's per-connection
/// ceiling.
fn body_ceiling() -> usize {
    usize::try_from(listener_caps::MAX_BYTES_PER_CONN).unwrap_or(usize::MAX)
}

/// Answer one viewer request from the data plane of the distribution this address resolves
/// it to ([`EdgeTarget`]).
///
/// `fingerprints` are the TLS fingerprints of the handshake this connection was opened with,
/// which only the connection says and which travel to the data plane with the request
/// ([`forwarded`]).
async fn answer(
    target: Arc<dyn EdgeTarget>,
    callback: EmbeddedEmulator,
    request: ::http::Request<::hyper::body::Incoming>,
    encrypted: bool,
    fingerprints: Option<::service_common::tls_client_fingerprint::ClientFingerprints>,
) -> ::http::Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    // One permit per request IN FLIGHT, taken BEFORE this request makes this service do
    // anything at all — before the stored records the admission is decided from are read and
    // before a byte of the body is: what the requests in flight cost at once is then the
    // in-flight cap times what one of them may cost, rather than the connection cap (or the
    // number of distributions) times it. Everything the permit covers is inside the request
    // deadline below as well, so neither bound leaves work outside it.
    let Ok(permit) = in_flight().try_acquire_owned() else {
        return generated(SERVICE_UNAVAILABLE, SERVER_BUSY);
    };
    let limited = Limited::new(body, body_ceiling());
    let served = ::tokio::time::timeout(request_deadline(), async move {
        // Held for the whole read and dispatch, and released with it.
        let _permit: OwnedSemaphorePermit = permit;
        let addressed = parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .or_else(|| parts.uri.host().map(str::to_string));
        if let Some(refused) = refused_before_the_edge(&parts, target.as_ref()) {
            return refused;
        }
        let Some(distribution) = target.distribution_of(addressed.as_deref()) else {
            // Either the create that opened this listener has not named its resource yet, or
            // this address routes the host the viewer addressed to no tenant: there is
            // nothing here to serve, reported as the edge reports a request it can resolve to
            // no distribution.
            return generated(BAD_GATEWAY, NO_DISTRIBUTION);
        };
        let Ok(collected) = limited.collect().await else {
            return generated(PAYLOAD_TOO_LARGE, BODY_TOO_LARGE);
        };
        let Some(forwarded) = forwarded(
            parts,
            collected.to_bytes(),
            &distribution,
            encrypted,
            fingerprints.as_ref(),
        ) else {
            return generated(BAD_GATEWAY, NO_DISTRIBUTION);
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
            // The data plane is this same process, so this is no answer about a
            // distribution; it is reported as the edge reports an answer it could not
            // produce.
            Err(_) => generated(BAD_GATEWAY, NO_DISTRIBUTION),
        }
    })
    .await;
    served.unwrap_or_else(|_| generated(GATEWAY_TIMEOUT, REQUEST_TIMED_OUT))
}

/// The request the data plane is handed for one viewer request: the same method, body and
/// headers, addressed to this service's own endpoint under the reserved data-plane path of
/// `distribution` — so the viewer path travels where this client can carry it.
///
/// The SCHEME of that address is the one the viewer dialled (`encrypted`), which is how the
/// data plane learns it: this one address serves both halves, and the scheme is what the
/// edge states to an origin as `CloudFront-Forwarded-Proto`.
///
/// The distribution segment is what makes this listener serve ONE distribution, so the
/// viewer path may not be able to walk out from under it: a path carrying a dot segment is
/// refused ([`within_the_distribution`]) rather than forwarded, and the built target is
/// checked to still begin with this distribution's own prefix before it is sent. `None` for
/// such a path, and for a viewer request that does not render as one — in both cases this
/// listener addresses nothing.
fn forwarded(
    parts: ::http::request::Parts,
    body: Bytes,
    distribution: &str,
    encrypted: bool,
    fingerprints: Option<&::service_common::tls_client_fingerprint::ClientFingerprints>,
) -> Option<RtRequest> {
    let viewer_path = within_the_distribution(parts.uri.path())?;
    let query = parts
        .uri
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let scheme = if encrypted { "https" } else { "http" };
    let within = format!("{EDGE_PATH_PREFIX}/{distribution}");
    let path = format!("{within}{viewer_path}");
    // The built path still names THIS distribution's data plane: a path that does not is not
    // forwarded at all, whatever it would have resolved to.
    if !path.starts_with(&format!("{within}/")) {
        return None;
    }
    let uri = format!("{scheme}://{SERVICE_ENDPOINT}{path}{query}");
    let mut builder = ::http::Request::builder()
        .method(parts.method.clone())
        .uri(uri)
        .header(::http::header::HOST, SERVICE_ENDPOINT);
    for (name, value) in parts.headers.iter() {
        if HEADERS_NOT_FORWARDED.contains(&name.as_str()) {
            continue;
        }
        builder = builder.header(name, value);
    }
    // The viewer's `Origin`, under the reserved name of this emulator's own: the data plane
    // decides the response headers policy's CORS group from it, and this leg stays a request
    // no browser sent.
    if let Some(origin) = parts
        .headers
        .get(::http::header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    {
        builder = builder.header(VIEWER_ORIGIN_HEADER, origin);
    }
    // The viewer's own TLS FINGERPRINTS, under reserved names of this emulator's own: only
    // the connection this address terminated says what the viewer's TLS stack offered, and
    // the web ACL in front of the distribution inspects it
    // (`FieldToMatch$JA3Fingerprint`). Like the `Origin` above, they travel under names no
    // client sets and no origin request carries.
    if let Some(fingerprints) = fingerprints {
        builder = builder
            .header(VIEWER_JA3_HEADER, &fingerprints.ja3)
            .header(VIEWER_JA4_HEADER, &fingerprints.ja4);
    }
    let built = builder.body(SdkBody::from(body)).ok()?;
    RtRequest::try_from(built).ok()
}

/// The viewer path as this listener may forward it, or `None` for one that could address
/// something other than this distribution's data plane.
///
/// The forwarded target carries the viewer path under `{EDGE_PATH_PREFIX}/{distribution}`,
/// and a relative path reference (RFC 3986 `.` and `..` segments, in any spelling a decoder
/// would read as one) is resolved by whoever resolves that target — so such a path could name
/// a prefix above the distribution's own. It is refused here instead, which is the answer a
/// listener gives a request it resolves to no distribution: a viewer addresses an object,
/// never a path above the distribution it addressed.
///
/// Two readings, because a check and the reader it protects have to SPLIT the path the same
/// way. A path carrying an ENCODED separator or an encoded `%` ([`OPAQUE_ESCAPES`]) is one
/// this reading cannot see the segments of: a reader that decodes before it resolves would
/// split it where this does not, so what it resolved would not be what was checked. Such a
/// path is refused whole. What is left is split on the separator, and each segment is read as
/// a DECODER reads it — through the crate that owns the encoding, so the spellings covered are
/// percent-encoding's own rather than a list kept here.
fn within_the_distribution(path: &str) -> Option<&str> {
    if !path.starts_with('/') {
        return None;
    }
    let lowercase = path.to_ascii_lowercase();
    if OPAQUE_ESCAPES
        .iter()
        .any(|escape| lowercase.contains(escape))
    {
        return None;
    }
    let dot_segment = path.split('/').any(|segment| {
        let decoded = ::percent_encoding::percent_decode_str(segment).decode_utf8_lossy();
        decoded == "." || decoded == ".."
    });
    (!dot_segment).then_some(path)
}

/// The escapes that make a path's own segment structure unreadable here: the two separators
/// RFC 3986 and a filesystem reader take (`/` and `\`) and the escape character itself, which
/// is how a second layer of encoding hides either of them. None of them names an object below
/// a distribution, so a path carrying one is refused rather than read.
const OPAQUE_ESCAPES: [&str; 3] = ["%2f", "%5c", "%25"];

/// The transport-safety refusals the core applies to its OWN HTTP listeners, applied here
/// from the core's own predicates so this address and a core listener decide them alike:
/// the `Host` allowlist (the DNS-rebinding guard a browser needs), the WebSocket refusal,
/// and the browser check. `None` lets the request through to the data plane.
///
/// `target` widens the `Host` allowlist by exactly the names this address ROUTES
/// ([`EdgeTarget::routes_host`]): a connection group's viewers address the TENANT's own
/// domain rather than the loopback address they dialled, so a name this service holds a
/// routed tenant record for is served there, and every other name is refused as before. The
/// admitted names are this service's own records — the same names the emulator's front door
/// already serves a viewer request on host-style — never a name taken from the request.
///
/// The browser check runs on every request a BROWSER CLASSIFIED — one carrying
/// `Sec-Fetch-Site`, the browser's own unforgeable statement about the site that caused it —
/// whatever its method, exactly as it does on a core HTTP listener, and the only thing that
/// differs is the allowlist it runs against: the ORIGINS the distribution this address serves
/// NAMES ([`EdgeTarget::granted_origins`]), through the CORS configuration of the response
/// headers policies its cache behaviours attach. That is a statement made through the CONTROL
/// plane, which no browser reaches, so it is an allowlist the operator of this emulator wrote,
/// carried by the core's own `RemoteOrigins::Exact` — read here from this service's own
/// records and never from the request. A distribution that names no origin therefore carries
/// the core's own default, admitting none, and a grant that admits an origin is announced where
/// the operator sees it ([`EdgeTarget::announce`]). Every browser request from another site is
/// refused before the edge as the core refuses it: this address is reachable from a page the
/// developer's browser visits, and CORS response headers would only hide the answer from that
/// page, not stop the request arriving.
///
/// What the check is NOT run on is a READ no browser classified: a request carrying no
/// `Sec-Fetch-*` at all whose method only reads
/// ([`crate::service::edge::viewer_admission::reads_only`]). The core already
/// serves such a client when it states no `Origin` either — "non-browser clients send neither
/// header" — and the `Origin` header alone does not make it one: it is a value any client may
/// state, and a server-side fetch, a proxy, a webview or a test harness states it. CloudFront
/// refuses no request for that header — a response headers policy's `CorsConfig` selects the
/// `Access-Control-*` headers an answer carries and gates nothing — so a read that carries
/// nothing but an `Origin` is served here, and what any page may READ of the answer stays the
/// browser's own decision, made from the headers that policy wrote
/// ([`crate::service::edge::response_headers`]). Narrow deliberately: a browser's own
/// classification still decides every request that carries one, and a method that could CHANGE
/// what the origin holds is checked whether a browser classified it or not.
///
/// The `allow_remote` the check is given is `true` because this address is a VIEWER data
/// plane and nothing else: it serves one distribution's objects, never this emulator's
/// control plane or its administrative endpoint, which is what that flag keeps a configured
/// remote origin away from.
fn refused_before_the_edge(
    parts: &::http::request::Parts,
    target: &dyn EdgeTarget,
) -> Option<::http::Response<Full<Bytes>>> {
    let header = |name: &str| parts.headers.get(name).and_then(|value| value.to_str().ok());

    // HTTP/1.1 requires a `Host`, and without an authority the rebinding guard cannot be
    // run at all, so a request carrying none is refused rather than served: this fails
    // CLOSED, exactly as the core's own HTTP listener does.
    let Some(host) = header("host").or_else(|| parts.uri.host()) else {
        return Some(generated(MISDIRECTED_REQUEST, HOST_REQUIRED));
    };
    let bare = ::service_common::data_plane_addressing::host_only(host);
    if !host_allowed(bare) && !target.routes_host(host) {
        return Some(generated(MISDIRECTED_REQUEST, HOST_NOT_ALLOWED));
    }
    if ::emulator_server::is_websocket_upgrade(
        header("connection"),
        header("upgrade"),
        header(":protocol"),
    ) {
        return Some(generated(NOT_IMPLEMENTED, NO_WEBSOCKETS));
    }
    // WHICH viewers this plane is served to is the plane's OWN reading, taken here exactly as
    // this emulator's own endpoint takes it for the same data plane
    // ([`crate::service::edge::viewer_admission`]): a read no browser classified is served
    // whatever `Origin` it states, and every request a browser classified is decided against
    // the origins the distribution this address serves NAMES.
    let refusal = crate::service::edge::viewer_admission::refusal(
        parts.method.as_str(),
        header(VIEWER_ORIGIN_SENT),
        header(VIEWER_CLASSIFICATION),
        || target.granted_origins(Some(host)),
    );
    if let Some(reason) = refusal {
        return Some(generated(FORBIDDEN, reason));
    }
    None
}

/// The two browser-set headers the admission above is decided from, named by the module that
/// states the rule.
const VIEWER_ORIGIN_SENT: &str = crate::service::edge::viewer_admission::ORIGIN;
const VIEWER_CLASSIFICATION: &str = crate::service::edge::viewer_admission::CLASSIFICATION;

/// Whether a viewer request's `Host` names the interface this address was bound on, by the
/// rule a core HTTP listener applies: a loopback `Host` on the default loopback bind (which
/// is what guards a browser against DNS rebinding), the operator's own address when they
/// bound a routable one, and any `Host` on a wildcard bind — there the operator exposed the
/// port deliberately and no single address names it.
fn host_allowed(host: &str) -> bool {
    if ::emulator_server::is_loopback_host(host) {
        return true;
    }
    let Ok(bound) = ::emulator_server::bind_address_from_env() else {
        return false;
    };
    bound.is_unspecified()
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<::std::net::IpAddr>()
            .is_ok_and(|named| named == bound)
}

/// What this address answers a request it could not hand to the data plane at all:
/// CloudFront's own status for an answer it produced itself instead of an origin's.
const BAD_GATEWAY: u16 = 502;

/// What it answers a request whose `Host` is not the address it serves, or that names none.
const MISDIRECTED_REQUEST: u16 = 421;

/// What it answers a WebSocket upgrade, which this address does not serve.
const NOT_IMPLEMENTED: u16 = 501;

/// What it answers a request a browser made cross-site.
const FORBIDDEN: u16 = 403;

/// What it answers a request that arrived while this service was already reading as many
/// viewer bodies as it reads at once.
const SERVICE_UNAVAILABLE: u16 = 503;

/// The body of an answer for a request shed at the in-flight cap.
const SERVER_BUSY: &str = "This address is serving as many requests as it can. Try again.\n";

/// What it answers a request that did not finish within one request deadline.
const GATEWAY_TIMEOUT: u16 = 504;

/// What it answers a request carrying more than one connection may.
const PAYLOAD_TOO_LARGE: u16 = 413;

/// The body of an answer for a request that reached no distribution.
const NO_DISTRIBUTION: &str = "This address serves no distribution.\n";

/// The body of an answer for a request larger than this address accepts.
const BODY_TOO_LARGE: &str = "This request is larger than this address accepts.\n";

/// The body of an answer for a request that outlasted one request deadline.
const REQUEST_TIMED_OUT: &str = "This request took longer than this address allows.\n";

/// The body of an answer for a request whose `Host` is not the address it serves.
const HOST_NOT_ALLOWED: &str = "This address does not serve that host.\n";

/// The body of an answer for a request that names no host at all, which no HTTP/1.1 request
/// may.
const HOST_REQUIRED: &str = "This address requires the host it is addressed by.\n";

/// The body of an answer for a WebSocket upgrade, which no distribution's edge serves.
const NO_WEBSOCKETS: &str = "This address does not serve WebSocket connections.\n";

/// The `Server` every answer this address generates NAMES the edge in: the value the data plane
/// behind it states on every answer CloudFront produced itself
/// ([`crate::service::edge::SERVER`]), stated once there so an answer made before the data plane
/// saw the request and one made inside it name the same edge.
const SERVER: &str = crate::service::edge::SERVER;

/// One answer of this address's own, for a viewer request the data plane never saw. Plain
/// text, as the edge's own generated answers are.
///
/// Every one of them NAMES the edge in its `Server` ([`SERVER`]): a refusal this address made —
/// a host it does not serve, a viewer a browser sent from another site, a message it could not
/// read as a request at all — is CloudFront's own answer and not an origin's, and the `Server`
/// is what tells the client which of the two refused it.
fn generated(status: u16, message: &str) -> ::http::Response<Full<Bytes>> {
    let body = Bytes::from(message.to_string());
    ::http::Response::builder()
        .status(status)
        .header("content-type", "text/plain; charset=utf-8")
        .header("server", SERVER)
        .body(Full::new(body.clone()))
        // Every argument is this function's own, so the builder cannot fail; answer a bare
        // status rather than panicking if it ever does.
        .unwrap_or_else(|_| {
            let mut response = ::http::Response::new(Full::new(body));
            *response.status_mut() = ::http::StatusCode::BAD_GATEWAY;
            response
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_viewer_path_that_could_leave_the_distribution_is_not_forwarded() {
        // Rows differ along WHERE the dot segment sits and HOW it is spelled — a leading,
        // middle and trailing segment, a single dot, percent-encoded dots in either case, a
        // second layer of encoding, and a dot segment hidden behind an encoded separator —
        // and along the ordinary paths that must still be forwarded: a dot inside a name, a
        // hidden file, the root, and a path whose query carries dots.
        let cases: [(&str, &str, bool); 16] = [
            ("the root", "/", true),
            ("an object", "/items/one.json", true),
            ("a dot inside a segment", "/a..b/c", true),
            ("a hidden file", "/.well-known/x", true),
            ("three dots", "/.../x", true),
            ("an encoded space in a name", "/my%20items/one", true),
            ("a leading parent segment", "/../2020-05-31/distribution", false),
            ("a parent segment in the middle", "/items/../../x", false),
            ("a trailing parent segment", "/items/..", false),
            ("a single dot segment", "/./items", false),
            ("a percent-encoded parent segment", "/%2e%2e/x", false),
            ("a percent-encoded parent segment, upper case", "/%2E%2E/x", false),
            ("a percent-encoded dot segment", "/%2e/x", false),
            ("a parent segment behind an encoded separator", "/items%2f..%2fx", false),
            ("a parent segment behind an encoded backslash", "/items%5c..%5cx", false),
            ("a double-encoded parent segment", "/%252e%252e/x", false),
        ];
        for (case, path, forwarded) in cases {
            let actual = within_the_distribution(path).is_some();
            assert_eq!(
                actual, forwarded,
                "case {case:?} ({path:?}): expected the path to be forwarded == \
                 {forwarded}, got {actual}"
            );
        }
    }
}
