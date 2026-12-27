// SPDX-License-Identifier: CC0-1.0

//! The DNS names a load balancer PUBLISHES, and the node addresses each one resolves to.
//!
//! `LoadBalancer$DNSName` is "the public DNS name of the load balancer" — the value a client is
//! handed and then RESOLVES — and Elastic Load Balancing publishes a second name beside it for
//! every Availability Zone the load balancer has a node in: the zone's own name prefixed to the
//! load balancer's, which a client that wants ONE zone's nodes resolves instead of the whole
//! load balancer's name. So one load balancer publishes a FAMILY of names, and what each one
//! stands for follows from one rule:
//!
//! * the load balancer's own name resolves to the addresses of EVERY node it has;
//! * `<zone>.<name>` resolves to the addresses of the nodes in THAT zone alone;
//! * `<zone>.<name>` naming a zone the load balancer has no node in resolves to nothing, which
//!   is the name that does not exist a resolver answers `NXDOMAIN` for, carrying the `SOA` of
//!   the zone the load balancer's own name sits in ([`zone_authority`]) — so a client can tell
//!   a zone with a node from a zone the load balancer is not attached to, which is the whole
//!   point of resolving a zonal name.
//!
//! The value the control plane PUBLISHES as `DNSName` is either that name itself — for a load
//! balancer this emulator could open no socket for — or the `host:port` of the socket it serves
//! the load balancer at ([`super::load_balancer_endpoint`], which states the reading in full).
//! Either way the value is one a client was HANDED and then RESOLVES — `DNSName` is "the public
//! DNS name of the load balancer" — so it stands for this load balancer's NODES exactly as the
//! name Elastic Load Balancing's own form gives it does
//! ([`super::LoadBalancerRecord::published_host`]): BOTH are answered here
//! ([`PublishedLoadBalancerNames::asked`]), so a client that resolves what the control plane
//! handed it is answered that load balancer's own node addresses — its IPv4 addresses as `A`
//! records and its IPv6 addresses as `AAAA` records — rather than nothing at all. The published
//! value is matched AS IT STANDS and carries nothing under it, while the zonal names sit under the
//! NAME ([`published_names`], [`published_value`]); a value made OUT of the published one — it
//! stripped of its port, or a label put in front of it — is no value this load balancer published
//! and resolves to nothing. The zone a name of this load balancer sits in is that name's
//! ([`zone_authority`]).
//!
//! WHICH addresses a node answers at is the SCHEME's and the ADDRESS TYPE's: "the nodes of an
//! Internet-facing load balancer have public IP addresses. … The DNS name of an Internet-facing
//! load balancer is publicly resolvable to the public IP addresses of the nodes", while "the
//! nodes of an internal load balancer have only private IP addresses … the DNS name of an
//! internal load balancer is publicly resolvable to the private IP addresses of the nodes"
//! (`CreateLoadBalancerInput$Scheme`) — and every `IpAddressType` but `ipv4` gives the load
//! balancer IPv6 addresses beside them, one per node out of the IPv6 range of that node's own
//! subnet ([`super::service_interfaces`]). A NODE is one of the service-managed elastic network
//! interfaces this service places in each subnet the load balancer is attached to, so the
//! addresses are read off the account's EC2 inventory at the instant the name is resolved — the
//! same records `DescribeNetworkInterfaces` answers with — and never minted here.
//!
//! A ZONAL SHIFT takes one zone out of the answer. "When you start a zonal shift, traffic for the
//! resource is no longer routed to the Availability Zone" (Amazon Application Recovery
//! Controller's `StartZonalShift`), and the answer this load balancer's own name resolves to is
//! where that happens: a client resolves the name and sends to the addresses it is given, so a
//! zone traffic is shifted away from is a zone whose node addresses the name no longer carries,
//! and a shift that is cancelled or has expired restores them. The shifts are ARC's records, in
//! ARC's store, which this service cannot read, so which zones are out of rotation is read off
//! the ONE shared register ARC records them in ([`::service_common::arc_zonal_shifts`]) at the
//! instant the name is resolved — the same fact ARC reports as a zero `appliedWeights` entry for
//! that zone. Only a value standing for the WHOLE load balancer is narrowed: a zonal name names
//! the nodes of ONE zone and is how a client addresses that zone deliberately, so what it stands
//! for is decided by whether the load balancer has a node there and by nothing else. A shift moves
//! traffic to the zones that are LEFT, so a load balancer with no other zone to move it to keeps
//! answering with the zone it has.
//!
//! The names are answered through the register the owning service records itself in
//! ([`::service_common::published_resource_names`]), which is what the resolvers of this
//! emulator ask: the service is recorded when it is mounted ([`register_published_names`]) and
//! every question is answered out of this store and EC2's, so a load balancer that has been
//! attached to another subnet, had its scheme's addresses change or been deleted is answered
//! out of what the two services hold NOW.
//!
//! This is the DNS half of the published value; the socket that answers AT the address is
//! [`super::load_balancer_endpoint`], and what a request addressed there is answered with is
//! [`crate::service::data_plane`].
//!
//! LOCK ORDER: this service's store is taken first and released before ARC's register and then
//! EC2's, exactly as [`super::service_interfaces`] takes the two it reads — neither ARC nor EC2
//! reaches this service, and no guard is held while the next store is taken, so no cycle exists.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_common::arc_zonal_shifts::ZonalTrafficShiftRegister;
use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState;
use super::ZonePlacement;

/// Record this service as the publisher of its load balancers' names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// stores. Nothing is recorded on an engine that vends no register, where a published name
/// simply resolves to nothing, as it did before one existed.
pub fn register_published_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(
        super::SERVICE_NAMESPACE,
        Arc::new(PublishedLoadBalancerNames {
            state,
            interfaces: ec2::service_state(engine),
            shifts: ZonalTrafficShiftRegister::of(engine),
        }),
    );
}

/// The names this service publishes, read off the two stores that hold the facts: the load
/// balancers and the account's network interfaces.
struct PublishedLoadBalancerNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the load
    /// balancer a create, a `SetSubnets` or a delete has just persisted.
    state: ::engine::ServiceState<ElbState>,
    /// The account's EC2 inventory, where a load balancer's own node interfaces live
    /// ([`super::service_interfaces`]); `None` on an engine that holds none, and then a node's
    /// address is the one address this emulator serves the load balancer at.
    interfaces: Option<::engine::ServiceState<ec2::ComAmazonawsEc2Amazonec2State>>,
    /// Which of a load balancer's Availability Zones traffic is SHIFTED AWAY FROM right now, read
    /// off the register the service holding the zonal shifts records them in
    /// ([`::service_common::arc_zonal_shifts`]); `None` on an engine that vends none, where no
    /// shift is in effect anywhere and every zone the load balancer has a node in answers.
    shifts: Option<ZonalTrafficShiftRegister>,
}

/// What ONE load balancer's published names come to for the name asked about: which of its own
/// node interfaces the name names, and whether their public or their private addresses are what
/// it resolves to.
struct Asked {
    /// The load balancer's own ARN, which is the identifier the service holding a zonal shift for
    /// it names it by ([`PublishedLoadBalancerNames::serving_zones`]).
    arn: String,
    /// The interfaces this load balancer holds in the account's inventory
    /// ([`super::LoadBalancerRecord::network_interface_ids`]) — its OWN nodes, so an interface
    /// of the account in one of the same subnets, and the node of another load balancer beside
    /// it, is never answered as one of this load balancer's.
    interfaces: Vec<String>,
    /// The zones whose nodes the name names, each with the subnet that put the load balancer
    /// there: every zone the load balancer is attached to for a value naming the WHOLE load
    /// balancer, and the one zone for that zone's own name.
    zones: Vec<ZonePlacement>,
    /// Whether the value asked about stands for the WHOLE load balancer — its own name, and the
    /// value the control plane published for it — rather than for one zone's nodes. A zonal shift
    /// narrows the first and not the second ([`PublishedLoadBalancerNames::serving_zones`]).
    whole_resource: bool,
    /// Whether this load balancer's nodes carry PUBLIC addresses, which is what its scheme
    /// decides ([`super::internet_facing_placement::placement_needs_internet_gateway`], this
    /// crate's one reading of that rule).
    public_nodes: bool,
    /// The `host` of the address this emulator serves the load balancer at, for a load balancer
    /// whose nodes the account's inventory holds no interface for — there is no interface to
    /// read an address off, and the one address it answers at is where its nodes are.
    served_host: Option<IpAddr>,
}

impl PublishedResourceNames for PublishedLoadBalancerNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = normalized(name);
        if asked.is_empty() {
            return None;
        }
        let (published, addresses) = match self.asked(&asked)? {
            Named::Nodes(published, asked) => (published, self.node_addresses(&asked)),
            Named::Absent(published) => (published, Vec::new()),
        };
        // A name of this load balancer's that names NO address — one whose nodes the account's
        // inventory holds nothing for, on an emulator serving it at no address of its own — is
        // still a name the zone it sits in decides: it is answered as one that does not exist,
        // with that zone's authority, rather than as an answer carrying no address.
        if addresses.is_empty() {
            return Some(PublishedNameAnswer::Nonexistent(zone_authority(&published)));
        }
        Some(PublishedNameAnswer::Addresses(addresses))
    }
}

/// What the name asked about is, for the load balancer whose own published name it sits under:
/// the nodes it names, or no name of that load balancer at all. Both carry that load balancer's
/// published name, which is what the zone deciding the name is read off ([`zone_authority`]).
enum Named {
    /// The name names nodes of the load balancer — every one of them, or one zone's.
    Nodes(String, Asked),
    /// The name sits under the load balancer's own published name and the load balancer
    /// publishes nothing under it: the zonal name of a zone it has no node in, and any other
    /// label somebody put in front of its name.
    Absent(String),
}

impl PublishedLoadBalancerNames {
    /// What `asked` names, as [`Named`] states it, or `None` for a name that sits under no load
    /// balancer's published name at all — a name this service decides nothing about.
    fn asked(&self, asked: &str) -> Option<Named> {
        let store = self.state.lock();
        for record in store.load_balancers.values() {
            // The value the control plane PUBLISHED as this load balancer's `DNSName` — "the
            // public DNS name of the load balancer", the ONE value a client is handed and then
            // RESOLVES ([`published_value`]) — stands for this load balancer's NODES, exactly as
            // the name kept beside it does: a client that resolves what it was handed is answered
            // the addresses of the load balancer it was handed it for, and nothing sits under
            // that value, because the zonal names of the load balancer sit under its NAME
            // ([`published_names`]).
            if published_value(record).is_some_and(|published| published == asked) {
                return Some(Named::Nodes(
                    asked.to_string(),
                    nodes_of(record, every_zone(record), true),
                ));
            }
            // And every NAME this load balancer publishes for a client to reach it by
            // ([`published_names`]), the zonal names of its own zones sitting under each. The
            // zone every name of this load balancer sits in is the matched value's
            // ([`zone_authority`]).
            for published in published_names(record) {
                let Some(zonal) = (match asked == published {
                    true => Some(None),
                    false => asked
                        .strip_suffix(published.as_str())
                        .and_then(|label| label.strip_suffix('.'))
                        .map(Some),
                }) else {
                    continue;
                };
                let zones: Vec<ZonePlacement> = match zonal {
                    // The load balancer's own name: every node it has.
                    None => every_zone(record),
                    // One zone's name: the node in that zone alone, and nothing at all for a
                    // zone this load balancer is not attached to.
                    Some(label) => record
                        .availability_zones
                        .iter()
                        .filter(|zone| zone.zone_name.eq_ignore_ascii_case(label))
                        .map(|zone| ZonePlacement {
                            subnet_id: zone.subnet_id.clone(),
                            zone_name: zone.zone_name.clone(),
                        })
                        .collect(),
                };
                if zones.is_empty() {
                    // A name under this load balancer's own name that it publishes nothing
                    // under: the zone its name sits in is what says so.
                    return Some(Named::Absent(published));
                }
                // A value naming the whole load balancer is the one a zonal shift narrows; a
                // zonal name names one zone and stands for its nodes whatever is in effect.
                let whole_resource = zonal.is_none();
                return Some(Named::Nodes(
                    published,
                    nodes_of(record, zones, whole_resource),
                ));
            }
        }
        None
    }

    /// The addresses the nodes of `asked` in its zones answer at: the public address of each
    /// node for a load balancer whose scheme gives its nodes one, and the private address of
    /// each otherwise, read off the account's own inventory.
    ///
    /// The zones are the ones still CARRYING traffic ([`Self::serving_zones`]), so a zone a zonal
    /// shift has taken out of rotation contributes no node address — and a load balancer every
    /// one of whose zones a shift covers still answers with the zones it has, so the narrowing
    /// cannot empty the answer of a load balancer that has a node somewhere.
    ///
    /// A load balancer the inventory holds no interface for — one placed where there was no
    /// inventory to put one in — is answered at the one address this emulator serves it at,
    /// which is where its nodes are reached here.
    fn node_addresses(&self, asked: &Asked) -> Vec<IpAddr> {
        // Read before the inventory is taken, and with this service's own store already
        // released, so no guard is held across either reading.
        let serving = self.serving_zones(asked);
        let mut addresses: Vec<IpAddr> = Vec::new();
        if let Some(state) = &self.interfaces {
            let store = state.lock();
            for (network_interface_id, interface) in &store.network_interfaces {
                let is_a_node = asked
                    .interfaces
                    .iter()
                    .any(|held| held == network_interface_id)
                    && interface.subnet_id.as_deref().is_some_and(|subnet| {
                        serving.iter().any(|zone| zone.subnet_id == subnet)
                    });
                if !is_a_node {
                    continue;
                }
                let held = match asked.public_nodes {
                    true => interface
                        .association
                        .as_ref()
                        .and_then(|association| association.public_ip.clone()),
                    false => interface.private_ip_address.clone(),
                };
                for address in held
                    .into_iter()
                    .chain(interface_ipv6_addresses(interface))
                    .filter_map(|address| address.parse::<IpAddr>().ok())
                {
                    if !addresses.contains(&address) {
                        addresses.push(address);
                    }
                }
            }
        }
        if addresses.is_empty() {
            addresses.extend(asked.served_host);
        }
        // IPv4 first, as a resolver that prefers it answers.
        addresses.sort_by_key(|address| (address.is_ipv6(), address.to_string()));
        addresses
    }

    /// The zones of `asked` whose nodes the value asked about still answers with: every zone it
    /// names, less the ones traffic is SHIFTED AWAY FROM for this load balancer right now.
    ///
    /// "When you start a zonal shift, traffic for the resource is no longer routed to the
    /// Availability Zone" (Amazon Application Recovery Controller's `StartZonalShift`), so while a
    /// shift is in effect the name a client resolves carries the addresses of the remaining zones'
    /// nodes alone, and a shift that is cancelled or has expired carries them all again. Which
    /// zones those are is ARC's own record, read off the shared register at the instant the name
    /// is resolved ([`::service_common::arc_zonal_shifts`]) and never accumulated here.
    ///
    /// A ZONE HAS TWO IDENTIFIERS — the account-independent ID (`usw2-az1`) ARC names one by and
    /// the account-scoped name this store holds for the subnet — so the zone is matched under
    /// either, which is exactly the pair this service registers a managed resource's zones under
    /// ([`super::zonal_shift_registration`]): the ID Amazon EC2 reports for the subnet, and the
    /// zone name for a subnet EC2 reports no ID for.
    ///
    /// Only a value naming the WHOLE load balancer is narrowed ([`Asked::whole_resource`]): a
    /// zonal name names the nodes of one zone, which is how a client addresses that zone
    /// deliberately, so a shift leaves it exactly as the load balancer's placement makes it.
    ///
    /// A shift moves traffic to the zones that are LEFT — "traffic for the resource is instead
    /// moved to other Availability Zones in the Amazon Web Services Region"
    /// (`StartZonalShiftRequest$awayFrom`) — so a load balancer that has no other zone to move it
    /// to keeps answering with the zone it has: the narrowing never empties the answer of a load
    /// balancer that has a node somewhere, which would publish its name as one that does not
    /// exist.
    fn serving_zones(&self, asked: &Asked) -> Vec<ZonePlacement> {
        let Some(shifts) = self.shifts.as_ref().filter(|_| asked.whole_resource) else {
            return asked.zones.clone();
        };
        if shifts.zones_shifted_away(&asked.arn).is_empty() {
            return asked.zones.clone();
        }
        let zone_ids = self.zone_ids_of(asked);
        let serving: Vec<ZonePlacement> = asked
            .zones
            .iter()
            .filter(|zone| {
                let zone_id = zone_ids
                    .get(&zone.subnet_id)
                    .map_or("", |zone_id| zone_id.as_str());
                // Under EITHER identifier the zone carries, which is the pair a registration of
                // this resource's zones is made under.
                !shifts.shifted_away_from(&asked.arn, &[zone_id, zone.zone_name.as_str()])
            })
            .cloned()
            .collect();
        match serving.is_empty() {
            true => asked.zones.clone(),
            false => serving,
        }
    }

    /// The Availability Zone ID Amazon EC2 reports for each subnet of `asked`, keyed by subnet id
    /// — the account-independent identifier ARC names a zone by, which only EC2 holds the pairing
    /// for. A subnet EC2 reports no ID for is simply left out, and the caller then has the zone
    /// NAME this store holds, which is what it falls back to.
    fn zone_ids_of(&self, asked: &Asked) -> ::std::collections::BTreeMap<String, String> {
        let Some(state) = &self.interfaces else {
            return ::std::collections::BTreeMap::new();
        };
        let store = state.lock();
        asked
            .zones
            .iter()
            .filter_map(|zone| {
                let zone_id = store
                    .subnets
                    .get(&zone.subnet_id)?
                    .availability_zone_id
                    .clone()?;
                Some((zone.subnet_id.clone(), zone_id))
            })
            .collect()
    }
}

/// Every NAME ONE load balancer publishes for a client to resolve it by, in the form a name is
/// compared in ([`normalized`]) and empty for a load balancer that has none: the NAME Elastic
/// Load Balancing's own form gives it ([`super::LoadBalancerRecord::published_host`]).
///
/// Each zonal name of the load balancer sits under that NAME, exactly as the zonal names of
/// Elastic Load Balancing's own form sit under the name it gives a load balancer. The VALUE the
/// control plane published as the load balancer's `DNSName` is answered beside them
/// ([`published_value`]) and carries no name under it.
fn published_names(record: &super::LoadBalancerRecord) -> Vec<String> {
    let named = normalized(&record.published_host);
    match named.is_empty() {
        true => Vec::new(),
        false => vec![named],
    }
}

/// The VALUE the control plane published as ONE load balancer's `DNSName`, in the form a name is
/// compared in ([`normalized`]) — and `None` for a load balancer that published none, and for one
/// whose published value IS the name above, which [`published_names`] already answers.
///
/// `LoadBalancer$DNSName` is "the public DNS name of the load balancer": the one value a client is
/// HANDED and then RESOLVES. This emulator publishes there the `host:port` of the socket it serves
/// the load balancer at ([`super::load_balancer_endpoint`], which states why), so the value a
/// client really resolves is that one — and it stands for this load balancer's nodes exactly as
/// the name kept beside it does, because it is the value the control plane published FOR THEM.
/// Nothing sits under it: a value carrying a port is one a client was handed whole, so it is
/// matched as it stands and the zonal names sit under the NAME.
fn published_value(record: &super::LoadBalancerRecord) -> Option<String> {
    let published = normalized(&record.dns_name);
    (!published.is_empty() && published != normalized(&record.published_host)).then_some(published)
}

/// Every zone ONE load balancer has a node in, with the subnet that put it there, which is what a
/// value naming the WHOLE load balancer — its own name, and the value the control plane published
/// for it — stands for.
fn every_zone(record: &super::LoadBalancerRecord) -> Vec<ZonePlacement> {
    record
        .availability_zones
        .iter()
        .map(|zone| ZonePlacement {
            subnet_id: zone.subnet_id.clone(),
            zone_name: zone.zone_name.clone(),
        })
        .collect()
}

/// What the nodes of `record` in `zones` come to for the value asked about ([`Asked`]) — the one
/// reading both the VALUE this load balancer publishes and each NAME it publishes are answered
/// through, so the two cannot stand for different nodes.
///
/// `whole_resource` is whether the value stands for the WHOLE load balancer, which is what decides
/// whether a zonal shift narrows the answer ([`PublishedLoadBalancerNames::serving_zones`]).
fn nodes_of(
    record: &super::LoadBalancerRecord,
    zones: Vec<ZonePlacement>,
    whole_resource: bool,
) -> Asked {
    Asked {
        arn: record.arn.clone(),
        interfaces: record.network_interface_ids.clone(),
        zones,
        whole_resource,
        public_nodes: super::internet_facing_placement::placement_needs_internet_gateway(
            record.family(),
            record.scheme.as_deref().unwrap_or_default(),
        ),
        // The address this emulator serves the load balancer at is where its nodes are reached
        // here, so it stands in for one wherever the account's inventory holds no interface to
        // read an address off.
        served_host: super::service_interfaces::served_node_address(record)
            .and_then(|host| host.parse::<IpAddr>().ok()),
    }
}

/// The IPv6 addresses one interface holds, for a load balancer reached over IPv6 as well: the
/// values `NetworkInterface$Ipv6Addresses` carries.
fn interface_ipv6_addresses(
    interface: &::service_com_amazonaws_ec2_amazonec2::ops::types::NetworkInterface,
) -> Vec<String> {
    interface
        .ipv6_addresses
        .iter()
        .flatten()
        .filter_map(|held| held.ipv6_address.clone())
        .collect()
}

/// `name` as it is compared: without the trailing dot that spells the root explicitly, and
/// case-folded, because a name is compared without regard to case (RFC 4343).
fn normalized(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The TTL the `SOA` of the zone a load balancer's names sit in carries, and the fields that
/// follow its mailbox: the serial, refresh, retry, expire and minimum an `SOA` value states
/// (RFC 1035 §3.3.13) — read through the tree's one reading of what the `SOA` of a zone Amazon
/// Web Services operates carries
/// ([`::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL`]), so two negative answers of this
/// emulator cannot state different ones.
///
/// The PRIMARY NAME SERVER is this machine's own name
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]): the zone is answered by the
/// resolvers of this emulator, which run here, and no name-server host is published for it — so
/// the record names where the authority really is rather than a host of AWS's own that nothing
/// here answers at.
fn zone_start_of_authority() -> String {
    format!(
        "{}. {}",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
        ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
    )
}

/// The AUTHORITY the zone a load balancer's names sit in states for a name it publishes nothing
/// under: that zone's own `SOA`, which a negative answer carries so a resolver can cache the
/// absence (RFC 2308 §3).
///
/// The ZONE is the published name without its first label — that label names the load balancer
/// itself, and the rest is the zone its name and every zonal name beside it sit in. A published
/// name of one label alone sits in no zone below the root, and then it is its own authority.
///
/// A published value that is an ADDRESS of this machine rather than a name
/// ([`super::LoadBalancerRecord::dns_name`], the address this emulator answers the load balancer
/// on) names no zone to take a label off: it names the interface the core binds its listeners
/// on, and the zone reserved for that interface
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]) is the one the names under it
/// sit in.
fn zone_authority(published: &str) -> ZoneAuthority {
    let host = ::service_common::data_plane_addressing::host_only(published);
    let zone = match host.parse::<IpAddr>().is_ok() {
        true => ::service_common::data_plane_addressing::LOOPBACK_ZONE.to_string(),
        false => published
            .split_once('.')
            .map_or(published, |(_label, zone)| zone)
            .to_string(),
    };
    ZoneAuthority {
        start_of_authority: zone_start_of_authority(),
        zone,
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}
