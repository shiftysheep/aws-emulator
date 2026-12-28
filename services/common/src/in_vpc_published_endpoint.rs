// SPDX-License-Identifier: CC0-1.0

//! What an ENDPOINT this emulator PUBLISHED resolves to inside a VPC: the address that endpoint
//! answers at, or the addresses of the interface VPC endpoint that privatises it.
//!
//! A service of this emulator publishes a resource's endpoint EITHER as the `host:port` a client
//! dials ([`crate::data_plane_addressing::listener_authority`]) or as a NAME it announces that
//! address under, and it records which service answers there
//! ([`crate::published_data_planes`]) — an API Gateway custom domain name's
//! `DomainName$regionalDomainName` is one of those published endpoints. A caller then writes a
//! record of its OWN pointing at that value, which is what the member is for ("you set up this
//! association by adding a DNS record that points the custom domain name to this regional domain
//! name"), so a resolver following that record arrives at the published value and has to answer
//! the ADDRESSES it stands for. That is the one reading here, for every resolver answering a
//! query asked INSIDE a VPC; a resolver answering one from the machine this emulator runs on
//! answers the same endpoint the address it is served at there
//! (`service_com_amazonaws_route53_awsdnsv20130401::state::ServedPlanes::served_address`), which
//! is the same interface read from the one vantage that can dial it.
//!
//! INSIDE A VPC one more fact decides it. "Indicates whether to associate a private hosted zone
//! with the specified VPC. The private hosted zone contains a record set for the default public
//! DNS name for the service for the Region"
//! (`CreateVpcEndpointRequest$PrivateDnsEnabled`): an available interface endpoint to a service,
//! created with private DNS, makes that service's own DNS names resolve, inside that VPC, to the
//! addresses of the endpoint's network interfaces instead of to the endpoint the Region publishes.
//! So a name that resolves to an endpoint THIS emulator serves for a service is answered with the
//! interfaces of that service's private endpoint wherever the VPC holds one — which is read off
//! the register the owning service records its in-VPC names in
//! ([`crate::vpc_resource_names`]), by the service's own default public DNS name
//! ([`crate::data_plane_addressing::partition_service_endpoint_host`]), the very name such an
//! endpoint intercepts.
//!
//! Where the VPC holds no such endpoint, the answer is the address the published endpoint itself is
//! reached at FROM INSIDE THE VPC ([`served_address`]): an endpoint this emulator serves on the
//! loopback interface the core binds its listeners on is reached there at the globally routable
//! address that interface stands at inside a VPC
//! ([`crate::data_plane_addressing::in_vpc_served_address_of`]), because a loopback address is the
//! querying client's own machine in every VPC and reaches nothing of this emulator.
//!
//! Read at the instant a query is carried, off the registers the publishing services write, so an
//! endpoint whose listener has closed resolves to nothing again and an interface endpoint that has
//! just come into service is observed by the next query. Nothing is duplicated and nothing is
//! resolved out on the network: every address answered here is an address of a plane this process
//! itself serves.
//!
//! LOCK ORDER: both registers are taken LAST by their own lock order, and this reading holds
//! neither while it asks the other.

use ::std::net::IpAddr;

use crate::published_data_planes::PublishedPlanes;
use crate::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};

/// The addresses the published endpoint `endpoint` resolves to inside the VPC `vpc_id`, for a
/// client asking in `region` — and `None` for a value no service of this emulator published an
/// endpoint at, which this reading decides nothing about.
///
/// `endpoint` is the value a record of the caller's own points at: the `host:port` of the
/// listener the owning service opened, or the name it announced that address under, spelled with
/// or without the trailing dot of a fully qualified name.
///
/// `published` is the register of those endpoints and `resources` the register of the names a
/// service's resources answer inside a VPC; an engine that vends neither has no published
/// endpoint and no interface endpoint anywhere, which is the position every query was in before
/// one existed.
#[must_use]
pub fn published_endpoint_addresses(
    published: Option<&PublishedPlanes>,
    resources: Option<&VpcResourceNameRegister>,
    vpc_id: &str,
    region: &str,
    endpoint: &str,
) -> Option<Vec<IpAddr>> {
    let authority = endpoint.trim().trim_end_matches('.');
    // Only an endpoint this emulator PUBLISHED resolves here: the register answers which service
    // opened the listener, and a value nothing published is a name this reading knows nothing
    // about rather than an address it may answer.
    let answering = published?.answering_service(authority)?;
    if let Some(private) =
        private_endpoint_addresses(resources, vpc_id, region, &answering, authority)
    {
        return Some(private);
    }
    Some(vec![served_address(authority)?])
}

/// The addresses the INTERFACE VPC ENDPOINT that privatises `service` in `vpc_id` answers on, and
/// `None` where that VPC holds no such endpoint in service.
///
/// Asked by the name the record POINTS AT, then by the service's own default public DNS name in
/// the Region ([`crate::data_plane_addressing::partition_service_endpoint_host`]) and then by that
/// name's WILDCARD form, because those are the names a private hosted zone of such an endpoint
/// holds a record set for (`CreateVpcEndpointRequest$PrivateDnsEnabled`) — a service that answers
/// each of its resources at a host of its own publishes the wildcard those hosts fall under, and
/// the published endpoint is one of them. So the answer comes from the service that owns
/// the endpoint and its interfaces rather than from a reading of the endpoints held here. An
/// endpoint whose interfaces hold no address of the family that register carries answers no
/// address, which is not a privatised endpoint for the client asking.
fn private_endpoint_addresses(
    resources: Option<&VpcResourceNameRegister>,
    vpc_id: &str,
    region: &str,
    service: &str,
    authority: &str,
) -> Option<Vec<IpAddr>> {
    let resources = resources?;
    let intercepted =
        crate::data_plane_addressing::partition_service_endpoint_host(service, region);
    // The ASKED name first: a service that answers every resource of it at a host of its own
    // publishes the WILDCARD those hosts fall under, so the name a record points at is itself a
    // name such an endpoint's private hosted zone holds. Then the service's own default public
    // DNS name, the one a service publishing a single name is intercepted on — and then that
    // name's WILDCARD form, which is the name a service of the first kind publishes and the
    // endpoint intercepts, a wildcard standing for the names BELOW a domain rather than for the
    // domain itself.
    let host = crate::data_plane_addressing::host_only(authority);
    let answered = resources
        .answer(vpc_id, host)
        .or_else(|| resources.answer(vpc_id, &intercepted))
        .or_else(|| resources.answer(vpc_id, &format!("*.{intercepted}")))?;
    let InVpcNameAnswer::Addresses(addresses) = answered else {
        return None;
    };
    let addresses: Vec<IpAddr> = addresses.into_iter().map(IpAddr::V4).collect();
    (!addresses.is_empty()).then_some(addresses)
}

/// The address the published endpoint `authority` is reached at INSIDE A VPC: the address it
/// spells where that address is one a client of the VPC can route to, and the address this
/// emulator's own interface is reached at from inside a VPC
/// ([`crate::data_plane_addressing::in_vpc_served_address_of`]) where the authority names the
/// LOOPBACK interface the core binds its listeners on — as an address literal of that interface
/// or as a name this emulator announces its own endpoints under, the zone RFC 6761 reserves for
/// it ([`crate::data_plane_addressing::names_the_loopback_interface`]).
///
/// A loopback address is, from any VPC, the querying client's OWN machine and reaches nothing of
/// this emulator, so it is never what such a client is answered; the address that interface is
/// reached at from a VPC is globally routable unicast, which is the class a client in a VPC
/// reads off a name AWS serves publicly. Nothing is DIALLED here either way: a client inside a
/// VPC reaches the plane through the register the owning service published it in
/// ([`crate::dialable_data_planes`], which resolves that address against the listener it was
/// published on), exactly as it reaches one by the name the service announced.
///
/// `None` for a value that is neither, whose address nothing here knows.
fn served_address(authority: &str) -> Option<IpAddr> {
    if let Some(reached) = crate::data_plane_addressing::in_vpc_served_address_of(authority) {
        return Some(reached);
    }
    let host = crate::data_plane_addressing::host_only(authority);
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    literal.parse::<IpAddr>().ok()
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    use super::*;

    /// The service whose endpoints the rows below are published for, and the VPC they are asked
    /// inside.
    const SERVICE: &str = "execute-api";
    const VPC: &str = "vpc-04b9f1";
    const REGION: &str = "us-east-1";

    /// A register of in-VPC names answering ONE name with the addresses of an interface endpoint,
    /// as the service that owns such an endpoint answers for it.
    struct Intercepting {
        /// The VPC the endpoint sits in.
        vpc_id: &'static str,
        /// The name its private hosted zone holds a record set for.
        name: String,
        /// The addresses of its network interfaces.
        addresses: Vec<Ipv4Addr>,
    }

    impl crate::vpc_resource_names::VpcResourceNames for Intercepting {
        fn in_vpc_name_answer(&self, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
            let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
            (vpc_id == self.vpc_id && asked == self.name)
                .then(|| InVpcNameAnswer::Addresses(self.addresses.clone()))
        }
    }

    /// RULE: a value a service of this emulator published an endpoint at resolves, inside a VPC,
    /// to the address that endpoint is reached at THERE — the globally routable address this
    /// emulator's own interface stands at inside a VPC for an endpoint served on that interface,
    /// and never a loopback address, which from any VPC is the querying client's own machine —
    /// and, inside a VPC holding an available interface endpoint with private DNS to the service
    /// answering there, to that endpoint's own interface addresses instead. A value nothing
    /// published resolves to nothing at all.
    ///
    /// The rows span what the reading generalises over: the forms a published endpoint takes (the
    /// `host:port` of a listener, a bracketed IPv6 authority, the NAME announced beside the
    /// address), the spellings a resolver hands one in (the trailing dot of a fully qualified
    /// name, another case), and the values outside the class (an address nothing published,
    /// another port of a published host, a name of somebody else's zone).
    #[test]
    fn a_published_endpoint_resolves_to_the_address_it_is_reached_at_in_the_vpc() {
        let engine = ::engine::InMemoryEngine::new();
        let published = PublishedPlanes::of(&engine).expect("the engine vends the register");
        let name = "d-a1b2c3d4e5.execute-api.us-east-1.localhost";
        for authority in ["127.0.0.1:41234", "[::1]:41235", name] {
            published.publish(authority, SERVICE);
        }
        let reached = crate::data_plane_addressing::IN_VPC_SERVED_ADDRESS.to_string();
        let reached_v6 = crate::data_plane_addressing::IN_VPC_SERVED_ADDRESS_V6.to_string();
        // (case, the value a record points at, the addresses it resolves to)
        let rows: &[(&str, &str, Option<&[&str]>)] = &[
            (
                "the address of the listener the endpoint is served on",
                "127.0.0.1:41234",
                Some(&[reached.as_str()]),
            ),
            (
                "the same address as a resolver hands a canonical name",
                "127.0.0.1:41234.",
                Some(&[reached.as_str()]),
            ),
            (
                "a bracketed IPv6 authority",
                "[::1]:41235",
                Some(&[reached_v6.as_str()]),
            ),
            (
                "the name announced beside that address",
                name,
                Some(&[reached.as_str()]),
            ),
            (
                "the same name in another case",
                "D-A1B2C3D4E5.EXECUTE-API.US-EAST-1.LOCALHOST.",
                Some(&[reached.as_str()]),
            ),
            ("another port of a published host", "127.0.0.1:41236", None),
            ("an address nothing published", "10.0.1.7:443", None),
            ("a name of somebody else's zone", "api.example.com", None),
        ];
        for (case, endpoint, expected) in rows {
            let answered =
                published_endpoint_addresses(Some(&published), None, VPC, REGION, endpoint);
            let reported: Option<Vec<String>> = answered
                .as_ref()
                .map(|addresses| addresses.iter().map(ToString::to_string).collect());
            let wanted: Option<Vec<String>> = expected
                .map(|addresses| addresses.iter().map(ToString::to_string).collect());
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected {wanted:?} for {endpoint:?}, got {reported:?}"
            );
            // No address a client inside a VPC is answered is one of its own machine's.
            for address in answered.into_iter().flatten() {
                assert!(
                    !address.is_loopback(),
                    "case {case:?}: expected no loopback address for {endpoint:?}, got \
                     {address:?}"
                );
            }
        }
    }

    /// RULE (the in-VPC half): an available interface endpoint with private DNS to the service
    /// answering at a published endpoint makes every value naming that endpoint resolve to the
    /// endpoint's own interface addresses, inside the VPC that holds it and nowhere else.
    #[test]
    fn a_private_endpoint_answers_for_the_service_it_privatises() {
        let engine = ::engine::InMemoryEngine::new();
        let published = PublishedPlanes::of(&engine).expect("the engine vends the register");
        published.publish("127.0.0.1:41234", SERVICE);
        let resources =
            VpcResourceNameRegister::of(&engine).expect("the engine vends the register");
        let interfaces = vec![Ipv4Addr::new(10, 0, 1, 42), Ipv4Addr::new(10, 0, 2, 97)];
        resources.registering(
            "ec2",
            Arc::new(Intercepting {
                vpc_id: VPC,
                // The service's default public DNS name in the Region, which is the name such an
                // endpoint's private hosted zone holds a record set for.
                name: format!("{SERVICE}.{REGION}.amazonaws.com"),
                addresses: interfaces.clone(),
            }),
        );
        // (case, the VPC the query is asked in, the Region, the addresses answered)
        let reached = IpAddr::V4(crate::data_plane_addressing::IN_VPC_SERVED_ADDRESS);
        let privatised: Vec<IpAddr> = interfaces.iter().copied().map(IpAddr::V4).collect();
        let rows: &[(&str, &str, &str, &[IpAddr])] = &[
            (
                "inside the VPC that holds the interface endpoint",
                VPC,
                REGION,
                &privatised,
            ),
            (
                "inside another VPC of the account",
                "vpc-0a0a0a",
                REGION,
                &[reached],
            ),
            (
                "asked for another Region, which that endpoint does not privatise",
                VPC,
                "eu-west-3",
                &[reached],
            ),
        ];
        for (case, vpc_id, region, expected) in rows {
            let answered = published_endpoint_addresses(
                Some(&published),
                Some(&resources),
                vpc_id,
                region,
                "127.0.0.1:41234",
            );
            let wanted: Vec<IpAddr> = expected.to_vec();
            assert_eq!(
                answered,
                Some(wanted.clone()),
                "case {case:?}: expected {wanted:?}, got {answered:?}"
            );
        }
    }

    /// An engine carrying no register of published endpoints resolves nothing here, which is the
    /// position every value was in before a service published one.
    #[test]
    fn an_engine_that_published_nothing_resolves_nothing() {
        let answered = published_endpoint_addresses(None, None, VPC, REGION, "127.0.0.1:41234");
        assert_eq!(
            answered, None,
            "expected no address for an engine with no published endpoint, got {answered:?}"
        );
    }
}
