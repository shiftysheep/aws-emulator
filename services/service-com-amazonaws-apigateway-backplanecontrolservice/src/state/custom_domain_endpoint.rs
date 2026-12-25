// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a REGIONAL custom domain name is reached at, and the socket that answers
//! there.
//!
//! `DomainName$regionalDomainName` is "the domain name associated with the regional
//! endpoint for this custom domain name. You set up this association by adding a DNS record
//! that points the custom domain name to this regional domain name" — the value a CLIENT is
//! handed, and what a client does with it is OPEN A CONNECTION. So the value published is the
//! `host:port` of a socket of THIS RECORD's own ([`CustomDomainEndpoint::authority`],
//! [`published_regional_domain_name`]), the tree's one reading of the address a service
//! publishes for a plane it serves on a core listener of its own
//! (`::service_common::data_plane_addressing::listener_authority`, and
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/state/load_balancer_endpoint.rs`
//! for the same reading of `LoadBalancer$DNSName`). Its host is then an interface THIS
//! EMULATOR is reached at, which is the only kind of host a listener of this process answers
//! on, and the port is this socket's own because the core assigns the port of every socket it
//! opens and nothing outside this process would otherwise know it.
//!
//! The NAME API Gateway's own form gives that endpoint is not lost: it is composed by the
//! tree's one composer of it ([`::service_common::regional_custom_domain_host`]) and kept
//! beside the address ([`super::DomainNameEntry::published_host`]), it is what every resolver
//! of this emulator answers with this record's socket ([`CustomDomainEndpoint::announces`],
//! which is where Route 53 reads whether an alias or a `CNAME` target names a plane of this
//! emulator) and what a request carrying it as its host is answered by
//! ([`crate::service::invoke::custom_domain_arrival`]). What it is not is the value a client
//! DIALS: nothing on the machine a client outside this process runs on resolves a name of
//! this emulator's own, so a record that published one published an address no client could
//! reach, while the control plane reported the domain name AVAILABLE.
//!
//! BOTH values are recorded in that register ([`CustomDomainEndpoint::announces`] for the name
//! and the open itself for the address), because a caller writes its own DNS record at whichever
//! of them it was handed — "you set up this association by adding a DNS record that points the
//! custom domain name to this regional domain name" — and a resolver following that record has
//! to answer the addresses the value stands for
//! (`::service_common::in_vpc_published_endpoint`, read by the resolvers that carry a query
//! asked inside a VPC, and `service_com_amazonaws_route53_awsdnsv20130401`'s own reading of an
//! alias target).
//!
//! That name has to STAND FOR something, so each regional custom domain name also gets a
//! socket of the EMULATOR's own, opened through the core
//! (`engine.listeners().tcp_plaintext(..)`, which owns the socket, the bind interface, the
//! port range and the connection caps) on the interface the published name resolves to.
//! Everything the front door of a custom domain exists for — the TLS handshake under the
//! certificate the domain names, the mutual TLS its truststore enforces, and the stage a base
//! path mapping routes to — is served there. A record of an engine that vends no listener at
//! all has no socket to publish, and then the name this service minted is published instead:
//! a value of the modelled shape, naming the record's own endpoint, for an emulator that can
//! hand out no dialable address of any kind.
//!
//! Only a REGIONAL record gets one: an edge-optimized domain name is served by the
//! CloudFront distribution API Gateway puts in front of it (`distributionDomainName`) and a
//! private one is reached through the VPC endpoints its endpoint configuration names, so
//! neither publishes this member at all.
//!
//! The socket is the ADDRESS, not the data plane: what a request it accepts is answered BY
//! — the api and stage its base path mapping names, that stage's methods, authorizers and
//! integrations — stays in [`crate::service::invoke`], which serves the same request however
//! it was addressed. What the socket itself owns is the TRANSPORT: the TLS termination and
//! the mutual-TLS contract ([`crate::service::custom_domain_socket`]).
//!
//! The socket's life is the domain name's: the handle is held on the store under the
//! record's own key, and dropping it (a delete, or a migration to another endpoint type)
//! closes the port and severs every connection in flight on it.

use ::smithy_server_runtime::EmbeddedEmulator;

/// What a REGIONAL record PUBLISHES as its `regionalDomainName`: the address this emulator
/// SERVES it at where it has one, and the name minted for its endpoint where this emulator
/// could open no socket at all.
///
/// Read by the tree's ONE reading of that choice
/// ([`::service_common::regional_custom_domain_host::published_endpoint_address`], shared with
/// API Gateway V2's `ApiGatewayDomainName`), so neither the two surfaces nor the create and the
/// migration can drift on it.
/// `served` is the `host:port` of the record's own socket
/// ([`CustomDomainEndpoint::authority`]) and `minted_host` the name composed for its endpoint
/// ([`super::regional_endpoint_domain_name`]), which is kept beside the published value either
/// way ([`super::DomainNameEntry::published_host`]) — see the module docs for why the address
/// is what a client is handed.
#[must_use]
pub fn published_regional_domain_name(served: Option<&str>, minted_host: &str) -> String {
    ::service_common::regional_custom_domain_host::published_endpoint_address(served, minted_host)
}

/// Whether `record` is served by the Region's API Gateway endpoint — the one kind of custom
/// domain name that publishes a `regionalDomainName` and so the one that gets an address of
/// its own.
///
/// The endpoint type is the record's own `endpointConfiguration.types` entry: `REGIONAL` is
/// documented for "a regional API and its custom domain name", and the `EDGE` and `PRIVATE`
/// records publish the CloudFront distribution's names and nothing at all respectively (see
/// [`super::DomainNameEntry`]).
#[must_use]
pub fn is_regional_domain_name(record: &super::DomainNameEntry) -> bool {
    record
        .endpoint_configuration
        .as_ref()
        .and_then(|configuration| configuration.types.as_ref())
        .is_some_and(|types| {
            types
                .iter()
                .any(|kind| kind == super::REGIONAL_ENDPOINT_TYPE)
        })
        && record.domain_name_id.is_none()
}

/// Whether `record` is reached at an address this emulator's front door answers at — a
/// custom domain name of a PUBLIC endpoint type, which is every type the model names a
/// published alias for: `EDGE` carries "the domain name of the Amazon CloudFront distribution
/// associated with this custom domain name" and `REGIONAL` "the domain name associated with
/// the regional endpoint", and a caller points its own DNS record at whichever it was given.
///
/// A PRIVATE record is not one: it publishes neither member and is reached through the VPC
/// endpoints its endpoint configuration names (`vpcEndpointIds` is "only supported for
/// `PRIVATE` endpoint type"), under the access associations that admit those endpoints — a
/// different address, with its own contract. Such a record is the one this service mints a
/// `domainNameId` for ("supported only for private custom domain names"), so both halves of
/// what makes it private are read.
///
/// What this decides is which records the data plane resolves a request's host against
/// ([`crate::service::invoke::custom_domain_arrival`]): the endpoint a client reaches an
/// edge-optimized or a regional record at is this one process, so which of them a request
/// arrived on changes nothing about the api its base path mapping names.
#[must_use]
pub fn is_publicly_addressed_domain_name(record: &super::DomainNameEntry) -> bool {
    record.domain_name_id.is_none()
        && record
            .endpoint_configuration
            .as_ref()
            .and_then(|configuration| configuration.types.as_ref())
            .is_some_and(|types| {
                types
                    .iter()
                    .all(|kind| kind != super::PRIVATE_ENDPOINT_TYPE)
            })
}

/// One regional custom domain name's own address: where it answers, and the handle that
/// keeps it open.
///
/// Dropping it closes the port, so the record is held for exactly as long as the domain
/// name it belongs to is served by a regional endpoint.
pub struct CustomDomainEndpoint {
    /// The `host:port` this emulator SERVES the domain name at: the address the socket
    /// answers on, which is the address its published name stands for.
    authority: String,
    /// The register of the addresses this emulator has announced, held so the NAME the create
    /// goes on to publish can be recorded there too ([`CustomDomainEndpoint::announces`]).
    /// `None` on an engine that vends no register.
    planes: Option<::service_common::published_data_planes::PublishedPlanes>,
    /// The record that says this emulator answers at the ADDRESS this socket is bound on, which
    /// is the value the record PUBLISHES as its `regionalDomainName`. Never read: it is held
    /// because dropping it withdraws the address, exactly as dropping the listener closes the
    /// port. `None` on an engine that vends no register.
    _answers_at: Option<::service_common::published_data_planes::AnnouncedPlane>,
    /// The record that says this emulator answers for the name kept beside that address, once
    /// the create has composed it. Never read, for the reason above.
    _announced: Option<::service_common::published_data_planes::AnnouncedPlane>,
    /// The listener itself. Never read: it is held because dropping it closes the port.
    _listener: ::emulator_server::ResourceListener,
}

impl ::std::fmt::Debug for CustomDomainEndpoint {
    /// Everything about this record that is not a live socket: the address it answers on.
    /// `ResourceListener` is not `Debug`.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("CustomDomainEndpoint")
            .field("authority", &self.authority)
            .finish()
    }
}

impl CustomDomainEndpoint {
    /// The `host:port` this emulator SERVES this custom domain name at: the address the
    /// socket answers on, which is what the record PUBLISHES as its `regionalDomainName`
    /// ([`published_regional_domain_name`]) and the address the name kept beside it stands
    /// for.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// Record `announced` — the NAME composed for this record's endpoint
    /// ([`::service_common::regional_custom_domain_host`], kept beside the address the member
    /// publishes) — as a name this emulator ANSWERS at, so a caller that points a DNS record
    /// at it is answered the address this socket is bound on
    /// (`::service_common::published_data_planes`, which is where Route 53 reads whether an
    /// alias or a `CNAME` target names a plane of this emulator).
    ///
    /// Held for exactly as long as this socket: the record is withdrawn when this handle
    /// drops, which is when the domain name is deleted or migrated to another endpoint type,
    /// so a name nothing answers at resolves to nothing again.
    pub fn announces(&mut self, announced: &str) {
        self._announced = self.planes.as_ref().map(|planes| {
            planes.announcing(announced, crate::service::invoke::EXECUTE_API_LABEL)
        });
    }
}

/// Open the socket one regional custom domain name is served on, and report the address it
/// answers at — or `None` when this engine vends no listeners, in which case the record still
/// publishes its own name and nothing of this emulator answers at it.
///
/// `domain_name_key` is the key the record is stored under
/// ([`super::domain_name_key`]), which is what the socket reads the record it serves by:
/// the key of a domain name never changes (no patch replaces `/domainName`), so the socket
/// always serves the record a client dialed the address of.
///
/// `callback` is the handle into the emulator this request is running within
/// (`ctx.callback()`), which is how a request the socket accepts reaches the stage its base
/// path mapping names, and how the truststore object is read: the socket is not a second
/// emulator, it is a second ADDRESS of this one.
pub async fn open_custom_domain_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: EmbeddedEmulator,
    domain_name_key: &str,
    region: &str,
) -> Option<CustomDomainEndpoint> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let handler = crate::service::custom_domain_socket::CustomDomainSocket::new(
        domain_name_key.to_string(),
        shared.state::<super::ComAmazonawsApigatewayBackplanecontrolserviceState>(),
        certificate_key_material_directory(engine),
        callback,
        region.to_string(),
        // The core's own TLS server, for a TLS connection whose domain name holds no
        // certificate material and enforces no mutual TLS. The certificate Certificate
        // Manager holds is served by the handler itself, which is the only way that
        // certificate can be the one presented.
        listeners.tls_upgrader().ok(),
    );
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one
    // built with no IO driver, which is what a host that drives this emulator in process
    // may hand a request — leaves this create without an address of its own instead of
    // taking the request down with it: the join answers `Err` and this answers `None`.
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
    let planes = ::service_common::published_data_planes::PublishedPlanes::of(engine);
    // The ADDRESS this socket answers at is the value the record PUBLISHES, so it is recorded
    // as an endpoint of this service's own: a resolver that follows a caller's record to that
    // value reads the addresses it stands for out of that register
    // (`::service_common::in_vpc_published_endpoint`), and a request sent to it is this plane's
    // ([`crate::service::invoke`]). Held for exactly as long as the port is open.
    let _answers_at = planes.as_ref().map(|planes| {
        planes.announcing(&authority, crate::service::invoke::EXECUTE_API_LABEL)
    });
    Some(CustomDomainEndpoint {
        authority,
        planes,
        _answers_at,
        _announced: None,
        _listener: listener,
    })
}

/// The SHARED certificate key-material directory in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// What a custom domain name PRESENTS is the certificate Certificate Manager holds for its
/// `regionalCertificateArn` — that service's resource, in that service's store, which this
/// one cannot see. The material a handshake needs (the leaf, its chain and the private key
/// that matches it) is held in ONE directory under one shared type
/// ([`::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory`]),
/// written by the service that holds the certificate and read here. The engine keys state by
/// TYPE, so a copy of its own in this service's state would be invisible to the writer.
///
/// `None` on an engine carrying no directory.
pub fn certificate_key_material_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory,
            >,
        )
}
