// SPDX-License-Identifier: CC0-1.0

//! What EVERY name server a public hosted zone is delegated to answers an IP-BASED (CIDR)
//! routing group with, and what answering one of those queries leaves the control plane
//! reporting.
//!
//! RULE: a query carrying an EDNS(0) client subnet (RFC 7871 § 6) is answered from the member of
//! the group whose CIDR location holds that subnet — a location holds a subnet its block
//! CONTAINS, so a subnet equal to the block or with a LONGER prefix inside it is held and one
//! with a SHORTER prefix, reaching outside the block, is not — and from the group's `*` default
//! member ("a `LocationName` with an asterisk '*' can be used to create a default CIDR record")
//! when no location holds it. Every name server the zone's own `DelegationSet` publishes answers
//! that query alike, because a client following the delegation may ask any of them, and each
//! answer carries the authority bit, no error, and the query's own client subnet echoed back
//! (RFC 7871 § 7.3's `FAMILY` and `SOURCE PREFIX-LENGTH`, which "MUST match the request").
//!
//! RULE: answering such a query is a READ. The blocks `ListCidrBlocks` reports for each location
//! of the collection, and the record sets `ListResourceRecordSets` reports at the group's name,
//! are exactly the ones `ChangeCidrCollection` and `ChangeResourceRecordSets` wrote — before the
//! queries and, unchanged, after them.
//!
//! The two sibling suites [`crate::ip_based_routing_answers`] and
//! [`crate::ip_based_default_record_fallback`] grade WHICH member answers at one name server;
//! this one grades the parts beside that: that the whole delegation agrees, that a group
//! published in ONE change batch is reported propagated before it is asked about, and that the
//! control-plane state the answers are read off is untouched by reading it.
//!
//! Nothing here is canned: the blocks are the ones `ChangeCidrCollection` stored, the record sets
//! are the ones `ChangeResourceRecordSets` wrote, and every answer comes back over the wire from
//! the name servers `CreateHostedZone` published for the zone.

use std::sync::Arc;

use service_common::authoritative_dns::Querier;
use simple_dns::RCODE;
use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{change, change_collection, create_collection, listed_blocks, PUT};
use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, escape_xml, Reply};
use crate::origin_routed_answers::{
    asked, ipv4, name_servers, served, Answered, ClientSubnet, FAMILY_IPV6, SOA_TYPE_CODE,
};

/// The zone the group below stands in.
const ZONE: &str = "ipdelegated.example.com";

/// The name the IP-based group stands at.
const GROUP: &str = "span.ipdelegated.example.com";

/// The TTL every member of the group is held for.
const TTL: i64 = 45;

/// The status `GetChange` reports for a change batch whose record sets the zone already answers
/// with ("INSYNC indicates that the changes have propagated to all Route 53 DNS servers").
const STATUS_INSYNC: &str = "INSYNC";

/// The locations the collection holds, as `(location, block)`: two IPv4 blocks far apart in the
/// address space and one IPv6 block, so a row can ask from either family.
const LOCATIONS: &[(&str, &str)] = &[
    ("east", "100.64.10.0/24"),
    ("west", "198.51.100.0/24"),
    ("six", "2001:db8::/32"),
];

/// The members of the group, as `(location, the one address that member answers with)`: one per
/// location of the collection and the `*` default beside them, each answering an address a row
/// can tell the others apart by.
const MEMBERS: &[(&str, &str)] = &[
    ("east", EAST),
    ("west", WEST),
    ("six", SIX),
    (DEFAULT_LOCATION, DEFAULT),
];

/// The default member's `LocationName` (`CidrRoutingConfig$LocationName`).
const DEFAULT_LOCATION: &str = "*";

/// The address the member bound to each location answers with, named for the rows below.
const EAST: &str = "192.0.2.11";
const WEST: &str = "192.0.2.12";
const SIX: &str = "192.0.2.13";
const DEFAULT: &str = "192.0.2.19";

/// An IPv6 client subnet of `prefix_bits` bits over `address`, beside the IPv4 one the harness
/// already frames ([`ipv4`]).
const fn ipv6(prefix_bits: u8, address: &'static [u8]) -> Option<ClientSubnet> {
    Some(ClientSubnet {
        family: FAMILY_IPV6,
        prefix_bits,
        address,
    })
}

/// One member of the group, as a change batch states it.
fn member(collection: &str, location: &str, address: &str) -> String {
    format!(
        "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
         <SetIdentifier>{}</SetIdentifier><CidrRoutingConfig><CollectionId>{}</CollectionId>\
         <LocationName>{}</LocationName></CidrRoutingConfig><TTL>{TTL}</TTL>\
         <ResourceRecords><ResourceRecord><Value>{address}</Value></ResourceRecord>\
         </ResourceRecords></ResourceRecordSet></Change>",
        escape_xml(GROUP),
        escape_xml(&format!("at-{}", location.replace('*', "default"))),
        escape_xml(collection),
        escape_xml(location)
    )
}

/// The collection, the zone and the published group every test below asks of.
struct Published {
    /// The router the control plane was driven through.
    router: MultiServiceRouter,
    /// The engine the register of the zone's name servers lives on.
    engine: Arc<engine::InMemoryEngine>,
    /// The CIDR collection the group's members are bound to.
    collection: String,
    /// The zone the group stands in.
    zone_id: String,
    /// Every name server the zone's own `DelegationSet` publishes.
    hosts: Vec<String>,
}

/// Create the collection and its locations, create the zone, and publish every member of
/// [`MEMBERS`] in ONE change batch — then wait for that batch to report propagated, which is
/// what a client does before it asks the zone's name servers.
async fn published_group() -> Published {
    let (router, engine) = served();
    let collection = create_collection(&router, "ip-based-delegation").await;
    for (location, block) in LOCATIONS {
        let applied =
            change_collection(&router, &collection, None, &change(location, PUT, &[block])).await;
        assert_eq!(
            applied.status, 200,
            "putting {block} into {location}: expected 200, got {} with body {}",
            applied.status, applied.body
        );
    }
    let created: Reply = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "ip-based-delegation", ""),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        created.status, created.body
    );
    let zone_id = created
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", created.body))
        .trim_start_matches("/hostedzone/")
        .to_string();
    let hosts: Vec<String> = created
        .all("DelegationSet/NameServers/NameServer")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        hosts.len() > 1,
        "the create must publish the servers the zone is delegated to; body {}",
        created.body
    );
    let changes: String = MEMBERS
        .iter()
        .map(|(location, address)| member(&collection, location, address))
        .collect();
    let written: Reply = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&changes, Some("the IP-based group the rows ask of")),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "publishing the IP-based group: expected 200, got {} with body {}",
        written.status, written.body
    );
    let change_id = written
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| {
            panic!(
                "the batch must answer a ChangeInfo Id; body {}",
                written.body
            )
        })
        .trim_start_matches("/change/")
        .to_string();
    let followed = call(&router, "GET", &format!("/2013-04-01/change/{change_id}"), "").await;
    assert_eq!(
        followed.first("ChangeInfo/Status"),
        Some(STATUS_INSYNC),
        "the batch the zone already answers with is reported propagated; body {}",
        followed.body
    );
    Published {
        router,
        engine,
        collection,
        zone_id,
        hosts,
    }
}

/// One row: the case, the client subnet the query states, and the one address every name server
/// of the zone answers it with.
type Row = (&'static str, Option<ClientSubnet>, &'static str);

/// The rows span what the rule generalises over: the containment direction on both sides of a
/// location's own prefix (a subnet equal to the block, two narrower than it, two wider than it),
/// which location holds the subnet (all three), a subnet in no location at all, a query stating
/// no client subnet, and both address families.
const ROWS: &[Row] = &[
    (
        "a client subnet equal to the east location's block",
        ipv4(24, &[100, 64, 10]),
        EAST,
    ),
    (
        "a single address inside the east block, a longer prefix than it",
        ipv4(32, &[100, 64, 10, 77]),
        EAST,
    ),
    (
        "a subnet narrower than the east block",
        ipv4(26, &[100, 64, 10, 64]),
        EAST,
    ),
    (
        "a subnet shorter than the east block, the supernet containing it",
        ipv4(23, &[100, 64, 10]),
        DEFAULT,
    ),
    (
        "a subnet far shorter than the east block, containing it",
        ipv4(16, &[100, 64]),
        DEFAULT,
    ),
    (
        "a subnet inside the west location's block",
        ipv4(25, &[198, 51, 100, 128]),
        WEST,
    ),
    (
        "a subnet in no location of the collection",
        ipv4(24, &[203, 0, 113]),
        DEFAULT,
    ),
    (
        "an IPv6 subnet inside the IPv6 location's block",
        ipv6(48, &[0x20, 0x01, 0x0d, 0xb8, 0x00, 0x01]),
        SIX,
    ),
    (
        "an IPv6 subnet outside every block",
        ipv6(32, &[0x20, 0x01, 0x0d, 0xb9]),
        DEFAULT,
    ),
    ("a query stating no client subnet at all", None, DEFAULT),
];

/// Assert one answer: no error, the authority bit, the one address the row expects, no
/// negative-answer `SOA` (the group answers this client), and the client subnet the query stated
/// echoed back.
fn assert_answer(case: &str, answered: &Answered, expected: &str, subnet: Option<ClientSubnet>) {
    assert_eq!(
        answered.code,
        RCODE::NoError,
        "case {case:?}: a query for a name the zone holds is answered without error, got \
         {answered:?}"
    );
    assert!(
        answered.authoritative,
        "case {case:?}: the zone's own name server answers with authority, got {answered:?}"
    );
    assert_eq!(
        answered.addresses,
        vec![expected.to_string()],
        "case {case:?}: expected the answer section to hold {expected:?}, got {answered:?}"
    );
    let soa: Vec<String> = answered
        .authority
        .iter()
        .filter(|(_name, record_type)| *record_type == SOA_TYPE_CODE)
        .map(|(name, _record_type)| name.clone())
        .collect();
    assert!(
        soa.is_empty(),
        "case {case:?}: an answered query carries no negative-answer SOA, got {answered:?}"
    );
    // "The FAMILY, SOURCE PREFIX-LENGTH, and ADDRESS … MUST match the request" (RFC 7871 § 7.3),
    // which is how the resolver reads that the server placed the very subnet it passed on.
    let expected_echo = subnet.map(|subnet| {
        (
            subnet.family,
            subnet.prefix_bits,
            subnet.prefix_bits,
            subnet.address.to_vec(),
        )
    });
    assert_eq!(
        answered.echoed_subnet, expected_echo,
        "case {case:?}: expected the reply to echo {expected_echo:?}, got {answered:?}"
    );
}

#[tokio::test]
async fn every_name_server_the_zone_publishes_answers_the_ip_based_group_alike() {
    let published = published_group().await;
    let plane = name_servers(&published.engine);
    for host in &published.hosts {
        for (case, subnet, expected) in ROWS {
            let case = format!("{case}, asked of {host}");
            let answered = asked(&plane, &case, host, GROUP, *subnet, &Querier::nowhere());
            assert_answer(&case, &answered, expected, *subnet);
        }
    }
}

/// What the control plane reports about the collection and the group, as
/// `(what was read, the values it reported)` rows: the blocks of every location, and the record
/// sets the zone holds — their names, types, identifiers, bound locations, values and TTLs.
async fn reported(
    router: &MultiServiceRouter,
    collection: &str,
    zone_id: &str,
) -> Vec<(String, Vec<String>)> {
    let mut rows: Vec<(String, Vec<String>)> = Vec::new();
    for (location, _block) in LOCATIONS {
        let (reply, held) = listed_blocks(
            router,
            &format!("/2013-04-01/cidrcollection/{collection}/cidrblocks?location={location}"),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "expected 200 from ListCidrBlocks for {location}, got {} with body {}",
            reply.status, reply.body
        );
        rows.push((
            format!("the blocks of {location}"),
            held.into_iter().map(|(_location, block)| block).collect(),
        ));
    }
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListResourceRecordSets, got {} with body {}",
        listed.status, listed.body
    );
    for member in [
        "ResourceRecordSet/Name",
        "ResourceRecordSet/Type",
        "SetIdentifier",
        "CidrRoutingConfig/CollectionId",
        "CidrRoutingConfig/LocationName",
        "ResourceRecord/Value",
        "ResourceRecordSet/TTL",
    ] {
        let mut reported: Vec<String> = listed
            .all(member)
            .into_iter()
            .map(str::to_string)
            .collect();
        // Compared as a SET: what the listing's own order is, is another rule's ([`listing_cursor_rules`]).
        reported.sort();
        rows.push((format!("the record sets' {member}"), reported));
    }
    rows
}

#[tokio::test]
async fn answering_the_group_leaves_the_collection_and_the_record_sets_as_they_were() {
    let published = published_group().await;
    let before = reported(&published.router, &published.collection, &published.zone_id).await;

    // Exactly the blocks that were PUT, read back per location: the record sets bound to a
    // location are no change to the collection it names.
    for (location, block) in LOCATIONS {
        let held = before
            .iter()
            .find(|(read, _values)| read == &format!("the blocks of {location}"))
            .map(|(_read, values)| values.clone())
            .unwrap_or_default();
        assert_eq!(
            held,
            vec![(*block).to_string()],
            "case {location:?}: expected the location to hold exactly the block that was PUT, \
             got {held:?}"
        );
    }
    // Every member of the group is reported, bound to the location it was created for.
    let locations = before
        .iter()
        .find(|(read, _values)| read == "the record sets' CidrRoutingConfig/LocationName")
        .map(|(_read, values)| values.clone())
        .unwrap_or_default();
    let mut expected: Vec<String> = MEMBERS
        .iter()
        .map(|(location, _address)| (*location).to_string())
        .collect();
    expected.sort();
    assert_eq!(
        locations, expected,
        "expected the zone to report one member per location, got {locations:?}"
    );

    // Now ask every row at every name server the zone publishes, then read the control plane
    // again: an answered query is a read, so nothing it was read off has moved.
    let plane = name_servers(&published.engine);
    for host in &published.hosts {
        for (case, subnet, expected) in ROWS {
            let case = format!("{case}, asked of {host}");
            let answered = asked(&plane, &case, host, GROUP, *subnet, &Querier::nowhere());
            assert_answer(&case, &answered, expected, *subnet);
        }
    }
    let after = reported(&published.router, &published.collection, &published.zone_id).await;
    assert_eq!(
        after, before,
        "answering the group changed what the control plane reports: expected {before:?}, got \
         {after:?}"
    );
}
