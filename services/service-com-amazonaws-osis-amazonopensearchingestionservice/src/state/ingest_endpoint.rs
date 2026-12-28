// SPDX-License-Identifier: CC0-1.0

//! The ingestion endpoint a pipeline PUBLISHES, and the addressings that endpoint is served
//! at.
//!
//! `Pipeline$IngestEndpointUrls` is "The ingestion endpoints for the pipeline, which you can
//! send data to": not a label a caller reads back, but an ingestion endpoint a client then
//! POSTS its records to, with the path its own Data Prepper `http` source declares appended.
//!
//! RULE: an entry carries the ONE address a client that was handed it can REACH — an address
//! this emulator itself answers the pipeline's ingestion endpoint at, dialled as it stands with
//! the source path appended. The member is no label: an entry a client cannot reach publishes no
//! ingestion endpoint at all, and the client is left with a name resolution failure where AWS
//! gives it an endpoint.
//!
//! What the create publishes is therefore the `host:port` of the SOCKET this emulator opened for
//! that pipeline ([`crate::state::ingest_socket`]): one port per pipeline, on the interface the
//! core binds, serving that pipeline's own Data Prepper source paths at the root of it — the
//! same reading of a published listener every data plane of this tree publishes
//! (`service_common::data_plane_addressing::published_listener_authority_reached_at`).
//!
//! The host this service's own FORM gives a pipeline,
//! `<pipeline-name>-<id>.<region>.osis.<zone>` ([`ingest_endpoint_host`]) — the shape the real
//! service publishes, over a zone this emulator may announce a name of its own in
//! (`service_common::data_plane_addressing::announced_zone_of_authority`) and never one AWS
//! serves — is kept BESIDE the published value and SERVED ([`addresses_endpoint`]), but is
//! published in no modelled member: nothing on the machine a client runs on resolves a name this
//! process minted, the one certificate this process presents names the loopback interface and the
//! address the core was bound on and no such name, and a resource listener of the core admits
//! only a `Host` that names the interface it is bound on. A client handed that name reaches
//! nothing, which is what the member exists to avoid.
//!
//! The value is resolved ONCE, by the create that mints the pipeline, and stored: the member is
//! an address a client keeps, so every later reporter answers the one address rather than
//! re-deriving a different one per request.
//!
//! Three addressings reach the one surface served there ([`crate::service::ingest_plane`]), and
//! all three answer out of the same records:
//!
//! * the pipeline's own SOCKET, which is what is PUBLISHED: resolved by
//!   [`addresses_published_socket`] — that address exactly, host for host and port for port,
//!   since the PORT is what says which pipeline answers there, leaving the whole path to that
//!   pipeline's own sources;
//! * PATH-style, on the endpoint this emulator answers every host at: the addressing of this
//!   tree's shared reading (`service_common::data_plane_addressing`, "a client on the machine
//!   this emulator runs on … reaches the emulator's own endpoint and carries in the PATH what
//!   it cannot carry in the host") — `https://<emulator endpoint>/_aws/osis/<pipeline-name>`
//!   ([`published_endpoint`]), resolved by [`addressed_pipeline`]. It is what a pipeline this
//!   emulator could open NO socket for publishes, since it is then the only address of this
//!   emulator the pipeline is reached at, and it is served for every other pipeline too: a client
//!   that resolves no name but the endpoint it is already configured with reaches the pipeline's
//!   sources under it;
//! * HOST-style, the pipeline-named host above, resolved by [`addresses_endpoint`] whatever port
//!   the request reached this emulator on, since the host is what names the pipeline. It is what
//!   an emulator served at no address of its own at all publishes — there is then no address of
//!   this process to hand out, and a value of the form the real service publishes is all the
//!   member can carry.
//!
//! And the published value is recorded as an address THIS service answers at
//! ([`announced_endpoint`]), so a client INSIDE this emulator that is handed the member
//! resolves it to this service and reaches the pipeline by it — nothing about the host says
//! which service answers for it.

use ::service_common::data_plane_addressing::{
    addressed_port, announced_zone_of_authority, dns_label, first_segment, host_only,
    reached_emulator_endpoint, served_endpoint_authority, EMULATOR_PATH_NAMESPACE, LOOPBACK_ZONE,
};

use super::ARN_SERVICE;

/// The segment that names THIS service's ingest plane behind
/// [`EMULATOR_PATH_NAMESPACE`]: the service's own name, so a path under the reserved
/// namespace that names another plane is that plane's and never this one's.
pub const DATA_PLANE_SEGMENT: &str = ARN_SERVICE;

/// How many labels an ingestion endpoint host carries before its zone:
/// `<pipeline-name>-<id>`, the Region, and this service's own name.
const LABELS_BEFORE_ZONE: usize = 3;

/// The scheme a published ingestion endpoint carries. This emulator serves its whole
/// surface over TLS, and the records a client sends to an ingestion endpoint go over TLS.
const PUBLISHED_SCHEME: &str = "https";

/// One pipeline's ingestion endpoint: the value it PUBLISHES, and the host that value names
/// (see the module docs).
#[derive(Debug, Clone)]
pub struct IngestEndpoint {
    /// `Pipeline$IngestEndpointUrls`: ONE ingestion endpoint a client sends data to, which for a
    /// pipeline with a public (non-VPC) source is an address THIS emulator answers that
    /// pipeline's sources at (see the module docs).
    pub published: Vec<String>,
    /// The host this service's own form gives the pipeline, which the endpoint is also served
    /// at ([`addresses_endpoint`]) and which the plane resolves a request carrying it by.
    pub host: String,
}

/// The ingestion endpoint of the pipeline a create has just minted: the address it publishes
/// and the host that address names, resolved once and stored.
///
/// `socket` is the address of the socket this emulator opened for the pipeline
/// ([`crate::state::open_ingest_socket`]), and `None` where it could open none. The published
/// value is the ADDRESS a client that is handed it reaches the pipeline at (see the module docs):
/// that socket, else this emulator's own endpoint carrying the pipeline in the path, else — for
/// an emulator served at no address of its own — the pipeline-named host, which is then all there
/// is to publish.
pub fn ingest_endpoint(
    parts: &::http::request::Parts,
    served_base: &str,
    region: &str,
    pipeline_name: &str,
    pipeline_arn: &str,
    socket: Option<&str>,
) -> IngestEndpoint {
    let authority = emulator_authority(parts, served_base);
    // The zone this emulator may announce a name of its own in, read off the address the
    // request reached it at — never a zone AWS serves.
    let zone = authority
        .as_deref()
        .map_or_else(|| LOOPBACK_ZONE.to_string(), announced_zone_of_authority);
    let host = ingest_endpoint_host(region, pipeline_name, pipeline_arn, &zone);
    let published = match (socket, authority.as_deref()) {
        // The pipeline's own port: one address of this emulator's own, carrying this one
        // pipeline's endpoint, which a client dials exactly as the member spells it.
        (Some(socket), _) => socket.to_string(),
        // No port of this pipeline's own could be opened, so what is left is this emulator's own
        // endpoint with the pipeline named in the path — the one other address the same surface
        // is served at.
        (None, Some(authority)) => published_endpoint(authority, pipeline_name),
        // And an emulator served at no address at all has no address of this process to publish.
        (None, None) => host.clone(),
    };
    IngestEndpoint {
        published: vec![published],
        host,
    }
}

/// `https://<authority>/_aws/osis/<pipeline name>` — one pipeline's ingest base on an
/// address this emulator answers on, in the path-style addressing [`addressed_pipeline`]
/// resolves, so appending the source path the pipeline's configuration declares addresses
/// that source.
///
/// It is SERVED for every pipeline, and PUBLISHED by a pipeline this emulator could open no
/// socket for, which is then the only address of this emulator its surface is reached at (see
/// the module docs): a client that resolves no name but the endpoint it is already configured
/// with reaches the pipeline's sources under it.
///
/// The pipeline's own NAME is the segment, so the plane resolves the very pipeline whose
/// record published the value: `PipelineName` is `^[a-z][a-z0-9\-]+$` (smithy_query: shape
/// PipelineName), which carries no authority or path delimiter, so a name cannot make the
/// published address name an authority or a path the caller chose.
pub fn published_endpoint(authority: &str, pipeline_name: &str) -> String {
    format!(
        "{PUBLISHED_SCHEME}://{authority}/{EMULATOR_PATH_NAMESPACE}/{DATA_PLANE_SEGMENT}/\
         {pipeline_name}"
    )
}

/// The address this emulator answers on for the client that made this request: the
/// emulator's own endpoint the request reached, else the port this process is served on, and
/// `None` for a request that addressed one of AWS's own hosts on an emulator served on no
/// port at all — which has no own address to publish.
pub fn emulator_authority(parts: &::http::request::Parts, served_base: &str) -> Option<String> {
    reached_emulator_endpoint(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    )
    .or_else(|| served_endpoint_authority(served_base))
}

/// The ingestion endpoint HOST this service's own form gives a pipeline, shaped
/// `<pipeline-name>-<id>.<region>.osis.<zone>` — the form the real service publishes an
/// ingestion endpoint at, with the zone AWS serves its own endpoints in replaced by `zone`,
/// the zone this emulator may announce a name of its own in.
///
/// It is an address the endpoint is SERVED at ([`addresses_endpoint`]) and is published in no
/// modelled member but for an emulator served at no address of its own, since nothing on the
/// machine a client runs on resolves it (see the module docs) — so a request that carries the
/// host and the record that answers it are still one host.
///
/// The fixed text is this service's own name and the separating dots; the variable parts are
/// the pipeline's name, the id minted for it, the Region the pipeline lives in and that zone.
///
/// The pipeline's name is written as ONE DNS label
/// (`service_common::data_plane_addressing::dns_label`), so a name carrying a host or path
/// delimiter cannot make the published value name an authority the caller chose. The id
/// segment is content-derived (a digest of the pipeline's own ARN, so it is stable across
/// reads, differs between two pipelines, and never leaks a clock or a request id) and uses
/// the same alphabet AWS's does.
pub fn ingest_endpoint_host(
    region: &str,
    pipeline_name: &str,
    pipeline_arn: &str,
    zone: &str,
) -> String {
    format!(
        "{}-{}.{region}.{ARN_SERVICE}.{zone}",
        dns_label(pipeline_name),
        endpoint_id(pipeline_arn)
    )
}

/// The generated id label of a pipeline's ingestion endpoint host: a digest of the
/// pipeline's own ARN, in the alphabet AWS's own id is written in.
fn endpoint_id(pipeline_arn: &str) -> String {
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(pipeline_arn.as_bytes());
    ::hex::encode(&digest[..5])
}

/// Record the endpoint a pipeline PUBLISHED as one THIS service answers at, for a client
/// INSIDE this emulator that is handed that value and sends its records there
/// (`service_common::published_data_planes`).
///
/// Nothing about a published address says which service answers for it — it is an address of
/// this emulator's own, which names no service at all — so the service that published it is the
/// one that records it, exactly as every other emulated service records an address it announced.
///
/// The record is HELD: dropping it withdraws the address, so a pipeline that has been deleted
/// leaves no address recorded as answering. `None` on an engine that vends no register, where
/// the published endpoint is answered at the front door alone
/// ([`crate::service::ingest_plane`]).
pub fn announced_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    published: &str,
) -> Option<::service_common::published_data_planes::AnnouncedPlane> {
    let planes = ::service_common::published_data_planes::PublishedPlanes::of(engine)?;
    Some(planes.announcing(published, ARN_SERVICE))
}

/// Whether `authority` addresses the socket one pipeline's ingestion endpoint is SERVED on:
/// that address exactly as the pipeline's record holds it, host for host and port for port.
///
/// A socket address is dialled AS GIVEN — a client opens a connection to it and appends its
/// source's path — and it is the PORT that says which pipeline answers there, since this
/// emulator opens one socket per pipeline on one interface. So the port is part of the question
/// here, which is what tells two pipelines' sockets apart; the host is compared the way every
/// host is ([`addresses_endpoint`]), ignoring case and a written root dot.
#[must_use]
pub fn addresses_published_socket(served: &str, authority: &str) -> bool {
    let published = served.trim_end_matches('.');
    let addressed = authority.trim_end_matches('.');
    !published.is_empty()
        && host_only(published).eq_ignore_ascii_case(host_only(addressed))
        && addressed_port(Some(published)) == addressed_port(Some(addressed))
}

/// Whether `authority` addresses the endpoint host `served`: the same host, whatever port
/// either names.
///
/// The HOST is what identifies the pipeline — it is the pipeline's own name that is in it —
/// and the port is only where this emulator is reached, which a front end re-addressing the
/// request may have changed. So a client that dials the host as the pipeline's record holds
/// it, and one that reaches this emulator's endpoint on another of its ports carrying that
/// host, both reach the pipeline it belongs to.
#[must_use]
pub fn addresses_endpoint(served: &str, authority: &str) -> bool {
    let published = host_only(served).trim_end_matches('.');
    let addressed = host_only(authority).trim_end_matches('.');
    !published.is_empty() && published.eq_ignore_ascii_case(addressed)
}

/// Whether `authority` is SHAPED like an ingestion endpoint of this service: a host whose
/// third label is this service's own name, followed by a zone — the shape
/// [`ingest_endpoint_host`] mints.
///
/// The reading for an address that names NO pipeline this service holds: a request to such a
/// host reached an ingestion endpoint of this service's, and the honest answer is that
/// nothing is served at that one ([`crate::service::ingest_plane::serve_unclaimed`]), rather
/// than that the path named an operation this service does not implement.
#[must_use]
pub fn ingest_address_shaped(authority: &str) -> bool {
    let host = host_only(authority).trim_end_matches('.');
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() > LABELS_BEFORE_ZONE
        && labels
            .get(LABELS_BEFORE_ZONE - 1)
            .is_some_and(|label| label.eq_ignore_ascii_case(ARN_SERVICE))
}

/// The pipeline a PATH-style ingest address NAMES and the path WITHIN that pipeline's
/// endpoint — the path the pipeline's own Data Prepper source is read against — or `None`
/// when the path does not address this plane at all.
///
/// The addressing is the published one the module docs describe: `/_aws/osis/<pipeline-name>`
/// and then the source's own path, so `/_aws/osis/my-pipeline/ingest` addresses `/ingest` of
/// `my-pipeline`.
pub fn addressed_pipeline(path: &str) -> Option<(&str, &str)> {
    let (namespace, rest) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != DATA_PLANE_SEGMENT {
        return None;
    }
    let (pipeline_name, source_path) = first_segment(rest)?;
    (!pipeline_name.is_empty()).then_some((pipeline_name, source_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request parts of a call that addressed `host`.
    fn addressed(host: &str) -> ::http::request::Parts {
        ::http::Request::builder()
            .uri("/2022-01-01/osis/createPipeline")
            .header(::http::header::HOST, host)
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0
    }

    /// RULE: a pipeline publishes an ADDRESS THIS EMULATOR ANSWERS it at — the socket opened for
    /// that pipeline, and the path-style address of the same surface on this emulator's own
    /// endpoint for a pipeline no socket could be opened for — so a client handed the member
    /// reaches the pipeline by using the value as it stands, and the plane resolves that very
    /// value back to the pipeline that published it.
    #[test]
    fn a_pipeline_publishes_an_address_this_emulator_answers_it_at() {
        /// One case: the pipeline, who called, where this emulator is served, the address of the
        /// socket opened for that pipeline, and the value it must publish — `None` for the
        /// pipeline-named host, which is all an emulator with no address of its own can publish.
        struct Row {
            case: &'static str,
            name: &'static str,
            host: &'static str,
            served_base: &'static str,
            socket: Option<&'static str>,
            published: Option<&'static str>,
        }
        let region = "us-west-2";
        let served = "https://127.0.0.1:39355";
        // The rows span what the rule generalises over: whether a socket of the pipeline's own
        // could be opened at all, the form that socket's address takes (a loopback literal, a
        // bracketed IPv6 one, a name an operator bound this emulator under), the pipeline's own
        // name, and the address the create reached this emulator at (a loopback literal with a
        // port and without one, a host of AWS's own, a name of an operator's own).
        let rows: &[Row] = &[
            Row {
                case: "a pipeline whose own socket is open, on the loopback endpoint",
                name: "orders-pipeline",
                host: "127.0.0.1:9297",
                served_base: served,
                socket: Some("127.0.0.1:41657"),
                published: Some("127.0.0.1:41657"),
            },
            Row {
                case: "another pipeline of the same emulator, with a socket of its own",
                name: "payments-pipeline",
                host: "127.0.0.1:9297",
                served_base: served,
                socket: Some("127.0.0.1:44403"),
                published: Some("127.0.0.1:44403"),
            },
            Row {
                case: "a socket on the IPv6 loopback",
                name: "orders-pipeline",
                host: "[::1]:9297",
                served_base: served,
                socket: Some("[::1]:52811"),
                published: Some("[::1]:52811"),
            },
            Row {
                case: "this emulator bound under a name of an operator's own",
                name: "audit-pipeline",
                host: "emulator.internal:8443",
                served_base: "https://emulator.internal:8443",
                socket: Some("emulator.internal:41657"),
                published: Some("emulator.internal:41657"),
            },
            Row {
                case: "a caller that resolves AWS's own hosts, the pipeline's socket open",
                name: "audit-pipeline",
                host: "osis.us-west-2.amazonaws.com",
                served_base: served,
                socket: Some("127.0.0.1:41657"),
                published: Some("127.0.0.1:41657"),
            },
            Row {
                case: "no socket of its own: the path-style address on the endpoint the create \
                       reached",
                name: "orders-pipeline",
                host: "127.0.0.1:9297",
                served_base: served,
                socket: None,
                published: Some("https://127.0.0.1:9297/_aws/osis/orders-pipeline"),
            },
            Row {
                case: "no socket, a caller that resolves AWS's own hosts: the endpoint this \
                       emulator is served at",
                name: "orders-pipeline",
                host: "osis.us-west-2.amazonaws.com",
                served_base: served,
                socket: None,
                published: Some("https://127.0.0.1:39355/_aws/osis/orders-pipeline"),
            },
            Row {
                case: "no socket and an endpoint naming no port",
                name: "orders-pipeline",
                host: "127.0.0.1",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                socket: None,
                published: Some("https://127.0.0.1/_aws/osis/orders-pipeline"),
            },
            Row {
                case: "no socket and no address of this emulator's own at all",
                name: "orders-pipeline",
                host: "osis.us-west-2.amazonaws.com",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                socket: None,
                published: None,
            },
        ];
        // Every pipeline of one emulator gets a socket of its own, so no two are handed one
        // address: the rows below assert each published value, and `published` collects them so
        // the two pipelines of one emulator can be told apart at the end.
        let mut published_addresses: Vec<String> = Vec::new();
        for Row {
            case,
            name,
            host,
            served_base,
            socket,
            published,
        } in rows
        {
            let arn = super::super::pipeline_arn(region, name);
            let endpoint =
                ingest_endpoint(&addressed(host), served_base, region, name, &arn, *socket);
            assert_eq!(
                endpoint.published.len(),
                1,
                "case {case:?}: a pipeline publishes one ingestion endpoint, got {:?}",
                endpoint.published
            );
            let only = &endpoint.published[0];
            let expected = published
                .map(ToString::to_string)
                .unwrap_or_else(|| ingest_endpoint_host(region, name, &arn, LOOPBACK_ZONE));
            assert_eq!(
                *only, expected,
                "case {case:?}: expected the published endpoint {expected:?}, got {only:?}"
            );
            // The plane resolves the very value that was published back to this pipeline: the
            // socket by its own address, the path-style value by the path it carries.
            match socket {
                Some(socket) => assert!(
                    addresses_published_socket(socket, only),
                    "case {case:?}: the published address must be the pipeline's own socket \
                     {socket:?}, got {only:?}"
                ),
                None if published.is_some() => {
                    let path = only
                        .split_once("://")
                        .and_then(|(_scheme, rest)| rest.find('/').map(|at| &rest[at..]))
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected a path-style address, got {only:?}")
                        });
                    assert_eq!(
                        addressed_pipeline(path),
                        Some((*name, "/")),
                        "case {case:?}: the published address must resolve to {name:?}, got \
                         {only:?}"
                    );
                }
                // The one case with no address of this emulator's own to publish.
                None => assert_eq!(
                    *only, endpoint.host,
                    "case {case:?}: expected the pipeline-named host, got {only:?}"
                ),
            }
            // A name this emulator minted reaches nothing on the machine a client runs on, so it
            // is published only where this emulator has no address of its own at all.
            assert_eq!(
                ingest_address_shaped(host_only(only)),
                published.is_none(),
                "case {case:?}: a name nothing resolves is published only where there is no \
                 address of this emulator to publish, got {only:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host_only(
                    only
                )),
                "case {case:?}: a zone AWS serves is never published, got {only:?}"
            );
            // The host this service's own form gives the pipeline is kept beside the published
            // address, and the plane addresses a request carrying it as this pipeline's.
            assert_eq!(
                endpoint.host,
                ingest_endpoint_host(
                    region,
                    name,
                    &arn,
                    &emulator_authority(&addressed(host), served_base)
                        .as_deref()
                        .map_or_else(|| LOOPBACK_ZONE.to_string(), announced_zone_of_authority)
                ),
                "case {case:?}: expected this service's own host form beside the address"
            );
            assert!(
                addresses_endpoint(&endpoint.host, &endpoint.host),
                "case {case:?}: the named host addresses the endpoint the record holds, got {:?}",
                endpoint.host
            );
            published_addresses.push(only.clone());
        }
        // The two pipelines of one emulator (the first two rows) are handed two addresses: one
        // socket per pipeline is what tells one pipeline's endpoint from another's.
        assert_ne!(
            published_addresses.first(),
            published_addresses.get(1),
            "case \"two pipelines of one emulator\": expected two addresses, got \
             {published_addresses:?}"
        );
    }

    /// RULE: beside the address it publishes, a pipeline keeps the ingestion-endpoint HOST this
    /// service's own form gives it — `<pipeline-name>-<id>.<region>.osis.<zone>` over the zone
    /// this emulator may announce a name of its own in, read off the address the create reached
    /// it at — and the endpoint is served at that host too, whatever the pipeline publishes.
    #[test]
    fn a_pipeline_keeps_this_services_own_host_form_beside_the_address_it_publishes() {
        /// One case: who called, where this emulator is served, and the zone the named host
        /// sits in.
        struct Row {
            case: &'static str,
            host: &'static str,
            served_base: &'static str,
            zone: &'static str,
        }
        let name = "orders-pipeline";
        let region = "us-west-2";
        let arn = super::super::pipeline_arn(region, name);
        let served = "https://127.0.0.1:39355";
        // The socket this emulator opened for the pipeline, which is what it publishes: the
        // named host below is kept whatever that address is.
        let socket = "127.0.0.1:41657";
        // The rows span what the rule generalises over: the form of the address this emulator
        // was reached at (an IPv4 literal with a port and without one, a loopback name, a name
        // an operator serves it under, a host of AWS's own) and the zone that address puts the
        // named host in.
        let rows: &[Row] = &[
            Row {
                case: "a client on the emulator's own loopback endpoint",
                host: "127.0.0.1:9297",
                served_base: served,
                zone: LOOPBACK_ZONE,
            },
            Row {
                case: "a client on a loopback name, this emulator served on no port",
                host: "localhost:41657",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                zone: LOOPBACK_ZONE,
            },
            Row {
                case: "this emulator served under a name of an operator's own",
                host: "osis.us-west-2.amazonaws.com",
                served_base: "https://emulator.internal:8443",
                zone: "emulator.internal",
            },
            Row {
                case: "a client on an endpoint naming no port",
                host: "127.0.0.1",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                zone: LOOPBACK_ZONE,
            },
            Row {
                case: "a client that resolves AWS's own hosts, this emulator served",
                host: "osis.us-west-2.amazonaws.com",
                served_base: served,
                zone: LOOPBACK_ZONE,
            },
            Row {
                case: "a client that resolves AWS's own hosts, served on no port at all",
                host: "osis.us-west-2.amazonaws.com",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                zone: LOOPBACK_ZONE,
            },
        ];
        for Row {
            case,
            host,
            served_base,
            zone,
        } in rows
        {
            let endpoint = ingest_endpoint(
                &addressed(host),
                served_base,
                region,
                name,
                &arn,
                Some(socket),
            );
            let endpoint_host = ingest_endpoint_host(region, name, &arn, zone);
            assert_eq!(
                endpoint.host, endpoint_host,
                "case {case:?}: expected the endpoint host {endpoint_host:?}, got {:?}",
                endpoint.host
            );
            // It names the pipeline in its first label, and never sits in a zone AWS serves.
            assert!(
                endpoint_host.starts_with(&format!("{name}-")) && ingest_address_shaped(
                    &endpoint_host
                ),
                "case {case:?}: the named host must name the pipeline, got {endpoint_host:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                    &endpoint_host
                ),
                "case {case:?}: a zone AWS serves is never announced, got {endpoint_host:?}"
            );
            // The endpoint is served at that host, whatever port a request carrying it reached
            // this emulator on — and what the pipeline PUBLISHES is the address of its socket.
            assert!(
                addresses_endpoint(&endpoint.host, &format!("{endpoint_host}:9297")),
                "case {case:?}: the named host addresses the endpoint the record holds, got {:?}",
                endpoint.host
            );
            assert_eq!(
                endpoint.published,
                vec![socket.to_string()],
                "case {case:?}: expected the pipeline's own socket to be published, got {:?}",
                endpoint.published
            );
        }
    }

    /// RULE: the host a published endpoint names identifies the pipeline whatever port either
    /// side names, and a host that is not that one addresses it not at all.
    #[test]
    fn a_published_host_is_addressed_whatever_port_it_carries() {
        let region = "eu-west-2";
        let arn = super::super::pipeline_arn(region, "orders");
        let published = format!(
            "{}:9297",
            ingest_endpoint_host(region, "orders", &arn, LOOPBACK_ZONE)
        );
        let other = ingest_endpoint_host(region, "payments", &arn, LOOPBACK_ZONE);
        let rows: Vec<(&str, String, bool)> = vec![
            ("the published value itself", published.clone(), true),
            (
                "the same host on another port",
                format!("{}:41657", host_only(&published)),
                true,
            ),
            ("the same host with no port", host_only(&published).to_string(), true),
            (
                "the same host in another case",
                host_only(&published).to_ascii_uppercase(),
                true,
            ),
            (
                "the same host with the root dot written",
                format!("{}.:9297", host_only(&published)),
                true,
            ),
            ("another pipeline's host", other, false),
            ("the emulator's own endpoint", "127.0.0.1:9297".to_string(), false),
            ("no host at all", String::new(), false),
        ];
        for (case, authority, expected) in &rows {
            let addresses = addresses_endpoint(&published, authority);
            assert_eq!(
                addresses, *expected,
                "case {case:?}: expected {expected:?} for {authority:?}, got {addresses:?}"
            );
        }
    }

    /// RULE: a published SOCKET address is addressed by that address alone — the port is part
    /// of it, because the port is what says which pipeline answers there.
    #[test]
    fn a_published_socket_is_addressed_by_its_own_port() {
        let published = "127.0.0.1:41657";
        // (case, the authority a request carried, whether it addresses the published socket)
        let rows: &[(&str, &str, bool)] = &[
            ("the published value itself", "127.0.0.1:41657", true),
            ("another pipeline's socket on the same interface", "127.0.0.1:44403", false),
            ("the emulator's own front door", "127.0.0.1:9297", false),
            ("the same port on another interface", "10.0.0.7:41657", false),
            ("the address with no port at all", "127.0.0.1", false),
            ("a pipeline-named host", "orders-1a2b3c4d5e.us-west-2.osis.localhost:41657", false),
            ("no host at all", "", false),
        ];
        for (case, authority, expected) in rows {
            let addresses = addresses_published_socket(published, authority);
            assert_eq!(
                addresses, *expected,
                "case {case:?}: expected {expected:?} for {authority:?}, got {addresses:?}"
            );
        }
        // A bracketed IPv6 socket keeps its own colons out of the port, so it is addressed by
        // the address it published and by no other port on the same interface.
        assert!(
            addresses_published_socket("[::1]:52811", "[::1]:52811"),
            "case \"an IPv6 socket\": expected its own address to address it"
        );
        assert!(
            !addresses_published_socket("[::1]:52811", "[::1]:9297"),
            "case \"an IPv6 socket on another port\": expected no match"
        );
        // A socket an operator bound under a NAME is addressed however a client spells its
        // case, which is the one reading every host of this module is compared by.
        assert!(
            addresses_published_socket("localhost:41657", "LOCALHOST:41657"),
            "case \"a named bind in another case\": expected its own address to address it"
        );
    }

    /// RULE: a host is shaped like an ingestion endpoint of this service when its third label
    /// is this service's name and a zone follows it.
    #[test]
    fn an_ingestion_endpoint_shape_is_read_off_the_host() {
        let rows: &[(&str, &str, bool)] = &[
            (
                "a pipeline's published host",
                "orders-1a2b3c4d5e.us-west-2.osis.localhost:9297",
                true,
            ),
            (
                "the host AWS publishes",
                "orders-1a2b3c4d5e.us-west-2.osis.amazonaws.com",
                true,
            ),
            (
                "a multi-label zone of this emulator's own",
                "orders-1a2b3c4d5e.us-west-2.osis.emulator.internal",
                true,
            ),
            ("the service's own endpoint host", "osis.us-west-2.amazonaws.com", false),
            ("the emulator's own address", "127.0.0.1:9297", false),
            ("another service's resource host", "orders-1a2b.us-west-2.es.localhost", false),
            ("a host with no zone after the service label", "orders-1a2b.us-west-2.osis", false),
            ("no host at all", "", false),
        ];
        for (case, authority, expected) in rows {
            let shaped = ingest_address_shaped(authority);
            assert_eq!(
                shaped, *expected,
                "case {case:?}: expected {expected:?} for {authority:?}, got {shaped:?}"
            );
        }
    }

    /// RULE: a path-style ingest address resolves to the pipeline it names and the source
    /// path within its endpoint; anything else addresses this plane not at all.
    #[test]
    fn a_path_style_address_resolves_the_pipeline_and_the_source_path() {
        /// One case: the path addressed, and the pipeline and source path it resolves to.
        struct Row {
            case: &'static str,
            path: &'static str,
            resolved: Option<(&'static str, &'static str)>,
        }
        let rows: &[Row] = &[
            Row {
                case: "the published base itself",
                path: "/_aws/osis/orders",
                resolved: Some(("orders", "/")),
            },
            Row {
                case: "the configured source path below it",
                path: "/_aws/osis/orders/ingest",
                resolved: Some(("orders", "/ingest")),
            },
            Row {
                case: "a deeper source path",
                path: "/_aws/osis/orders/log/ingest",
                resolved: Some(("orders", "/log/ingest")),
            },
            Row {
                case: "another plane under the same namespace",
                path: "/_aws/aoss/orders/ingest",
                resolved: None,
            },
            Row {
                case: "a control-plane path",
                path: "/2022-01-01/osis/getPipeline/orders",
                resolved: None,
            },
            Row {
                case: "the namespace with no pipeline named",
                path: "/_aws/osis",
                resolved: None,
            },
            Row {
                case: "a path that is not absolute",
                path: "orders/ingest",
                resolved: None,
            },
        ];
        for Row {
            case,
            path,
            resolved: expected,
        } in rows
        {
            let resolved = addressed_pipeline(path);
            assert_eq!(
                resolved, *expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
