// SPDX-License-Identifier: CC0-1.0

//! The DNS NAME a proxy publishes, and the parts of the proxy it is made of.
//!
//! `CreateProxyResponse$dnsName` is "The DNS name of the proxy", and `GetProxy`, `ListProxies`
//! and `UpdateProxyNetworkConfiguration` report the same value. It is the name a client takes,
//! hands to ITS OWN resolver and then dials — so it is a NAME of that proxy rather than a bare
//! address of whatever process answered the create.
//!
//! RULE: the value is a dotted DNS hostname MINTED FROM THE PROXY — its addressability scheme,
//! its own `name`, the id its ARN carries and the Region it was created in — under the zone this
//! emulator may announce a name of its own in. So:
//!
//! * the FIRST label names the proxy: [`INTERNAL_NAME_PREFIX`] for a proxy reachable by internal
//!   clients only (`ProxyIpAddressingConfiguration`, read by [`super::is_internal`]) and nothing
//!   for one that is internet-facing, then the proxy's own `name`, then its id — so a client can
//!   tell an internal proxy from an internet-facing one and can correlate a listed proxy's
//!   `dnsName` with its `arn` and `name`;
//! * the Region the proxy was created in is one of the labels, so a client can read the Region of
//!   the endpoint it was handed off the endpoint itself;
//! * the remaining labels are [`PROXY_DNS_LABEL`] and the zone this emulator announces in
//!   ([`announced_zone`]), which stands where the zone Elastic Load Balancing publishes its own
//!   names in stands: a name in a zone AWS serves resolves nowhere near this process or, worse,
//!   at genuine AWS infrastructure, so a client handed one would leave the emulated environment
//!   carrying the credentials it holds.
//!
//! The name is minted ONCE, by the create that mints the proxy's identity, and stored with the
//! proxy ([`super::Proxy::published_host`]): the parts it is made of are the parts of that
//! identity, which no later call changes — `UpdateProxyNetworkConfiguration` replaces a proxy's
//! subnets and security groups and carries no addressability — so every read reports the value
//! the create published, and `CreateProxy`, `GetProxy`, `ListProxies` and the network update all
//! render it from the one stored record.
//!
//! The name LEADS BACK HERE. It sits under the zone this emulator announces in, and the
//! resolvers of this emulator answer it with the address this process is served at
//! (`published_names`, over the register every such resolver asks), so a client inside the
//! emulated environment that resolves the published value reaches this emulator rather than
//! nothing at all. The member carries no port, exactly as the name AWS publishes carries none,
//! so a client completes it with the port of the protocol it speaks.
//!
//! Nothing of a REQUEST moves the answer: the proxy's own parts come from the record, and the
//! zone is read off the endpoint this emulator is SERVED at rather than off the host a request
//! stated, so a caller-written `Host` header cannot put the published name in a zone that caller
//! chose.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

/// The fixed text the first label of an INTERNAL proxy's published name begins with.
///
/// It is the addressability scheme, so an internet-facing proxy carries it nowhere in its name:
/// `internal` is "addressable for internal clients only"
/// ([`super::ADDRESSABILITY_INTERNAL`]), which is what the prefix states about the proxy.
pub const INTERNAL_NAME_PREFIX: &str = "internal-";

/// The label a proxy's published name carries ahead of its zone: the service family this
/// endpoint belongs to, which its own ARN namespace names ([`super::ARN_NAMESPACE`],
/// `elasticloadbalancing`) and which the names Elastic Load Balancing publishes for its own
/// resources carry.
///
/// The one part of a published name that is neither the proxy's nor the emulator's.
pub const PROXY_DNS_LABEL: &str = "elb";

/// The DNS ZONE this emulator may announce a name of its own in, for the emulator serving `ctx` —
/// the zone a proxy's published name is written over ([`proxy_dns_name`]).
///
/// The workspace's one reading of that question ([`addressing::announced_zone_of_authority`]),
/// applied to the address this emulator is SERVED at ([`OperationContext::endpoint`], "the base
/// URL a later request addresses… Callers send normally signed requests to it"): the zone RFC 6761
/// reserves for the loopback interface — the interface the core binds its listeners on — for an
/// emulator served at an address, the served name itself for one an operator serves under a name
/// of its own, and never a zone AWS publishes its own endpoints in.
///
/// Read off the SERVED base and not off the host a request STATED, because the zone a name of this
/// emulator's own sits in is the operator's: a caller-written host would otherwise put the name
/// this service publishes in a zone that caller chose, and a client that resolved it would leave
/// this emulator for whatever answers there. An emulator served on no endpoint of its own has no
/// address to read a zone off and binds every listener it opens on the loopback interface, so the
/// zone a resolver answers with that interface is the one such a proxy's name sits in
/// ([`addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn announced_zone(ctx: &OperationContext<'_>) -> String {
    match addressing::served_endpoint_authority(ctx.endpoint().as_str()) {
        Some(authority) => addressing::announced_zone_of_authority(&authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The name a proxy publishes as its `dnsName`: `[internal-]<name>-<id>.<region>.<label>.<zone>`
/// (see the module docs).
///
/// `internal` is whether the proxy is reachable by internal clients only
/// ([`super::is_internal`]), `id` the id its ARN carries, `region` the Region it was created in
/// and `zone` the zone this emulator may announce a name of its own in ([`announced_zone`]).
///
/// Each part the proxy contributes is written as ONE DNS label
/// ([`addressing::dns_label_as_written`], which also bounds a label's length), so a value
/// carrying a host or path delimiter cannot make the published name address an authority a
/// caller chose: a `:` would move the port and a `/` a path. The proxy's own `name` travels as
/// the caller wrote it — a DNS name is compared without regard to case (RFC 4343), and the
/// account holds the proxy under that name — while the id and the Region are written in the one
/// case a minted label has.
#[must_use]
pub fn proxy_dns_name(name: &str, id: &str, internal: bool, region: &str, zone: &str) -> String {
    let prefix = match internal {
        true => INTERNAL_NAME_PREFIX,
        false => "",
    };
    let name = addressing::dns_label_as_written(name);
    let id = addressing::dns_label(id);
    let region = addressing::dns_label(region);
    format!("{prefix}{name}-{id}.{region}.{PROXY_DNS_LABEL}.{zone}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a proxy's published name is minted from the proxy — the scheme prefix an internal
    /// proxy carries and an internet-facing one does not, then its own name and the id its ARN
    /// carries as the first label — with the Region as a label of its own, under the zone this
    /// emulator announces in.
    ///
    /// The rows span what the minting generalises over: the addressability scheme, the Region,
    /// the zone this emulator announces in, and a proxy name carrying the characters the model's
    /// `ProxyName` pattern admits (`^[a-zA-Z0-9][a-zA-Z0-9-]*[a-zA-Z0-9]$`, from
    /// `smithy_query(query="operation",operation="CreateProxy")`) — upper case and an interior
    /// hyphen included.
    #[test]
    fn a_proxys_published_name_is_minted_from_the_proxy() {
        // (case, name, id, internal, region, zone, the published name)
        let rows: &[(&str, &str, &str, bool, &str, &str, &str)] = &[
            (
                "an internal proxy",
                "my-proxy",
                "0123456789abcdef",
                true,
                "us-west-2",
                "localhost",
                "internal-my-proxy-0123456789abcdef.us-west-2.elb.localhost",
            ),
            (
                "an internet-facing proxy",
                "my-proxy",
                "0123456789abcdef",
                false,
                "us-west-2",
                "localhost",
                "my-proxy-0123456789abcdef.us-west-2.elb.localhost",
            ),
            (
                "another Region",
                "px",
                "fedcba9876543210",
                true,
                "eu-central-1",
                "localhost",
                "internal-px-fedcba9876543210.eu-central-1.elb.localhost",
            ),
            (
                "a name an operator serves this emulator under",
                "px",
                "fedcba9876543210",
                true,
                "eu-central-1",
                "emulator.test",
                "internal-px-fedcba9876543210.eu-central-1.elb.emulator.test",
            ),
            (
                "a name carrying upper case and a hyphen",
                "My-Proxy-7",
                "00ff00ff00ff00ff",
                false,
                "ap-southeast-2",
                "localhost",
                "My-Proxy-7-00ff00ff00ff00ff.ap-southeast-2.elb.localhost",
            ),
        ];
        for (case, name, id, internal, region, zone, want) in rows {
            let published = proxy_dns_name(name, id, *internal, region, zone);
            assert_eq!(
                published, *want,
                "case {case:?}: expected {want:?}, got {published:?}"
            );
            let labels: Vec<&str> = published.split('.').collect();
            // The first label names the proxy, scheme prefix included.
            let expected_first = format!(
                "{}{name}-{id}",
                match internal {
                    true => INTERNAL_NAME_PREFIX,
                    false => "",
                }
            );
            assert_eq!(
                labels.first().copied().unwrap_or_default(),
                expected_first,
                "case {case:?}: expected the first label {expected_first:?}, got {published:?}"
            );
            assert_eq!(
                labels.first().is_some_and(|label| label
                    .starts_with(INTERNAL_NAME_PREFIX)),
                *internal,
                "case {case:?}: the scheme prefix marks an internal proxy and only one, got \
                 {published:?}"
            );
            // The Region is a label of its own, so a client can read it off the endpoint.
            assert!(
                labels.contains(region),
                "case {case:?}: expected {region:?} among the labels of {published:?}"
            );
            // A host a client resolves and dials, in no zone AWS publishes its own endpoints in,
            // and no label longer than a label may be (RFC 1035).
            assert!(
                addressing::is_announceable_host(&published),
                "case {case:?}: {published:?} must be a host a client can resolve and dial"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: {published:?} must name no endpoint of AWS's own"
            );
            assert!(
                labels
                    .iter()
                    .all(|label| !label.is_empty()
                        && label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: every label of {published:?} must be one a DNS name may carry"
            );
        }
    }

    /// RULE: a proxy name a caller submitted cannot move the published name into an authority of
    /// the caller's choosing — every part the proxy contributes is ONE label.
    ///
    /// The rows are the delimiters that would do it: a label separator, the `:` that moves a port
    /// and the `/` that starts a path. The model's `ProxyName` pattern admits none of them, so
    /// this is the folding under a name no create could store rather than a case of the rule
    /// above.
    #[test]
    fn no_submitted_name_can_choose_the_published_authority() {
        // (case, the submitted name, the published name)
        let rows: &[(&str, &str, &str)] = &[
            (
                "a label separator",
                "px.example.com",
                "internal-px-example-com-0123456789abcdef.us-west-2.elb.localhost",
            ),
            (
                "a port delimiter",
                "px:9297",
                "internal-px-9297-0123456789abcdef.us-west-2.elb.localhost",
            ),
            (
                "a path delimiter",
                "px/etc",
                "internal-px-etc-0123456789abcdef.us-west-2.elb.localhost",
            ),
        ];
        for (case, name, want) in rows {
            let published = proxy_dns_name(name, "0123456789abcdef", true, "us-west-2", "localhost");
            assert_eq!(
                published, *want,
                "case {case:?}: expected the submitted name folded into one label ({want:?}), \
                 got {published:?}"
            );
        }
    }
}
