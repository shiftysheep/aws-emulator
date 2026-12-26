// SPDX-License-Identifier: CC0-1.0

//! The DNS NAME a proxy publishes, and where its labels come from.
//!
//! `CreateProxyResponse$dnsName` is "The DNS name of the proxy", and `GetProxy`, `ListProxies`
//! and `UpdateProxyNetworkConfiguration` report the same value. It is the one value a client
//! has to reach the proxy AND to recognise WHICH proxy it is looking at, so it is a NAME with
//! the structure the service gives it, not a bare address:
//!
//! * its FIRST label names the proxy — the proxy's own `name` followed by the id its ARN
//!   carries (`arn:…:proxy/<name>:<id>`) — behind [`INTERNAL_SCHEME_PREFIX`] when the proxy is
//!   addressable by internal clients only (`ip_addressing`), which is the scheme Elastic Load
//!   Balancing states in the first label of every name it publishes;
//! * the [`PROXY_DNS_LABEL`] label names this service, as the form the model's own examples
//!   carry does;
//! * the REGION the proxy was created in is one of the labels, so a client can tell the
//!   regional endpoint from the name alone;
//! * the ZONE the labels sit in is the one THIS emulator may announce a name of its own in
//!   ([`announced_zone`]) — the loopback zone for an emulator served at an address, and the
//!   name an operator serves it under for one served under a name. Never the zone AWS
//!   publishes its own endpoints in: a client handed a name there leaves the emulated
//!   environment carrying the credentials it holds.
//!
//! So a name is derived, per read, from the proxy's own stored identity and the request's
//! Region rather than from the host the request happened to arrive on: a create, a read, a
//! listing and a network update all publish the SAME name for one proxy, and two proxies never
//! publish the same name.
//!
//! Nothing serves Envoy traffic at that name: this slice of the service is its control plane,
//! and a socket that accepted a connection and spoke no protocol would be worse than none, so
//! none is opened. What a client of the control plane needs from the member is the proxy's
//! name, which is what it carries.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

/// The label every name this service publishes carries ahead of its Region, from the form the
/// model's own examples give a proxy (`<name>-<id>.elb-proxy.<region>.…`) — the one part of a
/// published name that is neither the proxy's nor the emulator's.
pub const PROXY_DNS_LABEL: &str = "elb-proxy";

/// The prefix the first label of an INTERNAL proxy's published name carries, as an internal
/// load balancer's published name carries it: the scheme, stated in the name.
pub const INTERNAL_SCHEME_PREFIX: &str = "internal-";

/// The DNS zone this emulator may ANNOUNCE a name of its own in, for the emulator serving
/// `ctx` — the zone a proxy's published name is written over ([`proxy_dns_name`]).
///
/// The workspace's one reading of that question
/// ([`addressing::announced_zone_of_authority`]), applied to the address this emulator is
/// SERVED at (`OperationContext::endpoint`): the loopback zone for an emulator served at an
/// address, the served name itself for one an operator serves under a name of its own, and
/// never a zone AWS publishes its own endpoints in.
///
/// Read off the SERVED base and not off the host a request STATED, because the zone a name of
/// this emulator's own sits in is the operator's: a caller-written host would otherwise put the
/// name this service publishes in a zone that caller chose, and a client that resolved it would
/// leave this emulator for whatever answers there.
#[must_use]
pub fn announced_zone(ctx: &OperationContext<'_>) -> String {
    match addressing::served_endpoint_authority(ctx.endpoint().as_str()) {
        Some(authority) => addressing::announced_zone_of_authority(&authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The name a proxy publishes as its `dnsName`: `[internal-]<name>-<id>.elb-proxy.<region>.<zone>`
/// (see the module docs for where each label comes from).
///
/// Each part is written as ONE DNS label, so a value carrying a host or path delimiter cannot
/// make the published name address an authority the caller chose: a `:` would move the port and
/// a `/` a path. The proxy's own `name` travels into it AS THE CALLER WROTE IT — a DNS name is
/// compared without regard to case (RFC 4343), and the account holds the proxy under that
/// name — while the Region label is the one the credential scope spells.
#[must_use]
pub fn proxy_dns_name(name: &str, id: &str, region: &str, internal: bool, zone: &str) -> String {
    let prefix = match internal {
        true => INTERNAL_SCHEME_PREFIX,
        false => "",
    };
    let label = addressing::dns_label_as_written(&format!("{prefix}{name}-{id}"));
    let region = addressing::dns_label(region);
    format!("{label}.{PROXY_DNS_LABEL}.{region}.{zone}")
}
