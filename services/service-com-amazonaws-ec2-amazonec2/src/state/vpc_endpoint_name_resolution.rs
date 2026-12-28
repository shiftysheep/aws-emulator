// SPDX-License-Identifier: CC0-1.0

//! What the DNS names an interface VPC ENDPOINT answers on RESOLVE TO inside the VPC that holds
//! the endpoint: the private addresses of the endpoint network interfaces the endpoint is served
//! through.
//!
//! "(Interface endpoint) The DNS entries for the endpoint" (`VpcEndpoint$DnsEntries`) are the
//! names a client resolves to reach the endpoint, and an interface endpoint IS its endpoint
//! network interfaces — so each of those names stands for the addresses of the interfaces that
//! answer it: the endpoint-wide regional name for every interface the endpoint has, a ZONAL name
//! for the one interface in that Availability Zone (which is what pins traffic to a zone), and a
//! private DNS name the endpoint intercepts for every interface, that name being answered by the
//! endpoint's private hosted zone inside the VPC.
//!
//! Read off the entries the endpoint STORES
//! ([`crate::ops::create_vpc_endpoint::dns_entries`]) rather than re-derived here, so a name this
//! answers for is exactly a name `DescribeVpcEndpoints` reports for the endpoint, and a name no
//! endpoint of the VPC answers on is not answered at all.
//!
//! Nothing here writes: it is one reading of what the store already holds, for the in-VPC DNS
//! data plane that answers a client's query. The components of OTHER crates that carry such a
//! query reach it through the register they ask for every resource name of a VPC
//! ([`::service_common::vpc_resource_names`]), which this module records this store in when the
//! service is mounted ([`register_as_the_vpc_endpoint_names`]) instead of either side holding a
//! copy of the endpoints, their names or their interfaces' addresses. That register entry is
//! this store's whole answer for a name asked inside a VPC, so it carries the OTHER name this
//! store answers there beside the endpoints': the Amazon-provided private hostname of an instance
//! of the VPC ([`super::vpc_instance_name_address`]).
//!
//! LOCK ORDER: the register is asked with no guard of the carrying component held, and this
//! reading takes only this service's own store and releases it before answering.

use ::std::net::Ipv4Addr;
use ::std::sync::Arc;

use ::service_common::vpc_resource_names::{
    InVpcNameAnswer, VpcResourceNameRegister, VpcResourceNames,
};

use super::*;

/// The IPv4 and IPv6 addresses the name `asked` stands for inside the VPC `vpc_id`, in the order
/// the endpoint reports its interfaces — and `None` for a name no interface endpoint of that VPC
/// answers on, which is a question this reading decides nothing about rather than one it answers
/// with no address.
///
/// `asked` is compared as a DNS name is: without the root dot a resolver accepts and without
/// regard to case, since a resolver may hand on either spelling.
///
/// An endpoint that is still being provisioned answers nothing: its names resolve once the
/// endpoint is in service, which is the state its interfaces are in service in
/// (`VPC_ENDPOINT_STATE_AVAILABLE`) — until then the entries are reported with the hosted zone
/// that has not published them yet.
#[must_use]
pub fn vpc_endpoint_name_addresses(
    store: &ComAmazonawsEc2Amazonec2State,
    vpc_id: &str,
    asked: &str,
) -> Option<Vec<String>> {
    let asked = asked.trim().trim_end_matches('.').to_ascii_lowercase();
    if asked.is_empty() {
        return None;
    }
    for endpoint in store.vpc_endpoints.values() {
        if endpoint.vpc_id.as_deref() != Some(vpc_id)
            || endpoint.state.as_deref() != Some(VPC_ENDPOINT_STATE_AVAILABLE)
        {
            continue;
        }
        let answers = endpoint
            .dns_entries
            .iter()
            .flatten()
            .filter_map(|entry| entry.dns_name.as_deref())
            .any(|name| endpoint_name_answers(name, &asked));
        if !answers {
            continue;
        }
        // WHICH interfaces answer it: the one in the zone a ZONAL name names, and every interface
        // of the endpoint for a name that names no zone. A zonal name carries its zone as the
        // trailing component of the first label, which is how a client asks for one zone's
        // addresses rather than the endpoint's.
        let zone = zone_of_endpoint_name(store, endpoint, &asked);
        return Some(
            endpoint
                .network_interface_ids
                .iter()
                .flatten()
                .filter_map(|interface_id| store.network_interfaces.get(interface_id))
                .filter(|interface| {
                    zone.as_deref().is_none_or(|zone| {
                        interface
                            .availability_zone
                            .as_deref()
                            .is_some_and(|held| held == zone)
                    })
                })
                .flat_map(|interface| {
                    interface
                        .private_ip_address
                        .clone()
                        .into_iter()
                        .chain(interface.ipv6_address.clone())
                })
                .collect(),
        );
    }
    None
}

/// The addresses the interface VPC ENDPOINT `vpc_endpoint_id` ANSWERS ON, whatever name it was
/// reached by: the addresses of the endpoint network interfaces it is served through, in the
/// order the endpoint reports them.
///
/// An interface endpoint IS its endpoint network interfaces, so every name of it — its own
/// endpoint-specific names, each private DNS name it intercepts, and a record another service
/// publishes POINTING AT the endpoint ("a list of VpcEndpointIds of an API (RestApi) against
/// which to create Route53 ALIASes", which is such a record) — stands for exactly these
/// addresses. This is the reading for that last case: a service that publishes a name of its own
/// for one of its resources AT an endpoint of this account resolves it here rather than holding a
/// copy of the endpoint's interfaces.
///
/// Empty for an id the account has no endpoint under, for an endpoint still being provisioned —
/// its addresses are answered once it is in service, as its own names are — and for one served
/// through no interface at all.
#[must_use]
pub fn vpc_endpoint_interface_addresses(
    store: &ComAmazonawsEc2Amazonec2State,
    vpc_endpoint_id: &str,
) -> Vec<String> {
    let Some(endpoint) = store.vpc_endpoints.get(vpc_endpoint_id) else {
        return Vec::new();
    };
    if endpoint.state.as_deref() != Some(VPC_ENDPOINT_STATE_AVAILABLE) {
        return Vec::new();
    }
    endpoint
        .network_interface_ids
        .iter()
        .flatten()
        .filter_map(|interface_id| store.network_interfaces.get(interface_id))
        .flat_map(|interface| {
            interface
                .private_ip_address
                .clone()
                .into_iter()
                .chain(interface.ipv6_address.clone())
        })
        .collect()
}

/// Whether the name `published` an endpoint announces ANSWERS the query for `asked`.
///
/// The name itself does, as a resolver compares a DNS name: without the root dot either
/// spelling may carry and without regard to case (RFC 4343).
///
/// A name the SERVICE publishes as a WILDCARD answers for every name under the domain it
/// covers as well (RFC 4592 §2.1.1: a `*` label matches any name below its owner that no
/// closer name covers). That is the one record such a service's private hosted zone holds —
/// the Amazon API Gateway `execute-api` plane answers every REST API of a Region at a host of
/// its own, the Glue sessions plane every session, Amazon S3 every bucket — so an endpoint
/// that intercepts the wildcard answers for each of those per-resource hosts inside its VPC,
/// which is what makes one of them reachable there at all. The wildcard does NOT answer for
/// the domain itself, which is a name of its own and not one below the `*` label.
///
/// `asked` is already the queried name read as a DNS name is: trimmed, without the root dot
/// and case-folded ([`vpc_endpoint_name_addresses`]).
fn endpoint_name_answers(published: &str, asked: &str) -> bool {
    let published = published.trim().trim_end_matches('.');
    if published.eq_ignore_ascii_case(asked) {
        return true;
    }
    let Some(domain) = published.strip_prefix("*.") else {
        return false;
    };
    let under = format!(".{}", domain.to_ascii_lowercase());
    asked.len() > under.len() && asked.ends_with(&under)
}

/// The Availability Zone the name `asked` of `endpoint` names, or `None` for a name that names
/// the endpoint as a whole — its regional name, and each private DNS name it intercepts.
///
/// A zonal name is the endpoint's regional name with `-<zone>` appended to its first label, so the
/// zone is read back by asking which of the zones the endpoint is placed in the first label ends
/// with. The zones come from the SUBNETS the endpoint is served through, the same source the
/// names were built from, so a zone no interface of this endpoint sits in is never read out of a
/// name.
fn zone_of_endpoint_name(
    store: &ComAmazonawsEc2Amazonec2State,
    endpoint: &VpcEndpoint,
    asked: &str,
) -> Option<String> {
    let first_label = asked.split('.').next()?;
    endpoint
        .subnet_ids
        .iter()
        .flatten()
        .filter_map(|subnet_id| store.subnets.get(subnet_id))
        .filter_map(|subnet| subnet.availability_zone.clone())
        .find(|zone| first_label.ends_with(&format!("-{}", zone.to_ascii_lowercase())))
}

/// This store, as the register of in-VPC resource names asks it about a name.
#[derive(Clone)]
pub struct VpcEndpointNames(::engine::ServiceState<ComAmazonawsEc2Amazonec2State>);

/// Written by hand rather than derived: what is diagnosable here is how many endpoints the store
/// holds names for, which is read off the store itself.
impl ::std::fmt::Debug for VpcEndpointNames {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("VpcEndpointNames")
            .field("endpoints", &self.0.lock().vpc_endpoints.len())
            .finish()
    }
}

impl VpcResourceNames for VpcEndpointNames {
    fn in_vpc_name_answer(&self, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
        let store = self.0.lock();
        // A name no endpoint of this VPC answers on is one this service's own zones do not cover
        // at all, which the register leaves to the resolver that asked; a name an endpoint DOES
        // answer on stands for the addresses of the interfaces that answer it, of which this
        // register carries the IPv4 ones — so an endpoint reached over IPv6 alone answers a name
        // that EXISTS carrying no address of the family this register reports, rather than looking
        // like a name nothing publishes.
        if let Some(addresses) = vpc_endpoint_name_addresses(&store, vpc_id, name) {
            return Some(InVpcNameAnswer::Addresses(
                addresses
                    .iter()
                    .filter_map(|address| address.parse::<Ipv4Addr>().ok())
                    .collect(),
            ));
        }
        // The other name this store answers inside a VPC: the AMAZON-PROVIDED PRIVATE HOSTNAME of
        // an instance of that VPC, which "the Amazon-provided DNS server resolves"
        // (`Instance$PrivateDnsName`) with the instance's own private IPv4 address — the one
        // reading of that name ([`vpc_instance_name_address`]), so a resolver answers the very
        // name `DescribeInstances` reports, whichever hostname type gave the instance its name.
        vpc_instance_name_address(&store, vpc_id, name)
            .map(|address| InVpcNameAnswer::Addresses(vec![address]))
    }
}

/// Record this store as what answers the names of its VPC endpoints inside the engine's VPCs,
/// which this service does when it is mounted on one ([`crate::service::EmulatedService::new`]).
///
/// A component of ANOTHER crate that resolves a query asked inside a VPC — the DNS server of the
/// VPC a running function is attached to, the resolver of a command run on a managed node — then
/// reads the names and the addresses out of that register instead of holding a copy of them.
pub fn register_as_the_vpc_endpoint_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    if let (Some(register), Some(state)) = (
        VpcResourceNameRegister::of(engine),
        crate::state::service_state(engine),
    ) {
        register.registering(EC2_ENDPOINT_PREFIX, Arc::new(VpcEndpointNames(state)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a name an endpoint announces answers the query for that name itself, and a name the
    /// SERVICE publishes as a WILDCARD answers for every name BELOW the domain it covers (RFC
    /// 4592 §2.1.1) — which is how one record of an endpoint's private hosted zone covers every
    /// per-resource host a service answers under its own domain — while the domain itself, a name
    /// beside it and a name of another zone are none of its.
    ///
    /// The rows span what the reading generalises over: the form of the published name (a plain
    /// host, a wildcard), how far below the wildcard's domain the asked name sits (one label,
    /// several), the spellings a resolver hands a published name in (the root dot, another case),
    /// and the names outside the class (the wildcard's own domain, a name whose last labels only
    /// end with it, another zone's name).
    #[test]
    fn a_published_name_answers_for_itself_and_a_wildcard_for_every_name_below_it() {
        // (case, the name the endpoint announces, the name asked about, whether it answers)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the plain name the endpoint announces",
                "logs.us-west-2.amazonaws.com",
                "logs.us-west-2.amazonaws.com",
                true,
            ),
            (
                "the same name announced with the root dot",
                "logs.us-west-2.amazonaws.com.",
                "logs.us-west-2.amazonaws.com",
                true,
            ),
            (
                "the same name announced in another case",
                "LOGS.US-WEST-2.AMAZONAWS.COM",
                "logs.us-west-2.amazonaws.com",
                true,
            ),
            (
                "a per-resource host one label below a wildcard",
                "*.execute-api.us-west-2.amazonaws.com",
                "abc1230000.execute-api.us-west-2.amazonaws.com",
                true,
            ),
            (
                "a host several labels below a wildcard",
                "*.s3.us-west-2.amazonaws.com",
                "object.bucket.s3.us-west-2.amazonaws.com",
                true,
            ),
            (
                "the domain the wildcard covers, which is a name of its own",
                "*.execute-api.us-west-2.amazonaws.com",
                "execute-api.us-west-2.amazonaws.com",
                false,
            ),
            (
                "a name that merely ends with the wildcard's domain",
                "*.execute-api.us-west-2.amazonaws.com",
                "notexecute-api.us-west-2.amazonaws.com",
                false,
            ),
            (
                "a name of another zone entirely",
                "*.execute-api.us-west-2.amazonaws.com",
                "api.example.com",
                false,
            ),
            (
                "another name under the same domain as a plain published name",
                "logs.us-west-2.amazonaws.com",
                "abc.logs.us-west-2.amazonaws.com",
                false,
            ),
        ];
        for (case, published, asked, expected) in rows {
            let answers = endpoint_name_answers(published, asked);
            assert_eq!(
                answers, *expected,
                "case {case:?}: expected {published:?} to answer {asked:?} = {expected}, got \
                 {answers}"
            );
        }
    }
}
