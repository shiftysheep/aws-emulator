// SPDX-License-Identifier: CC0-1.0

//! What an IP-BASED (CIDR) routing group answers an EDNS(0)-client-subnet query with, over each
//! transport a client carries such a query on and from each vantage a client asks from.
//!
//! RULE: which member of an IP-based group answers a query is decided by the EDNS(0) client subnet
//! the query states (RFC 7871 § 6) and by nothing else the CARRIER of that query states — the
//! member whose CIDR location holds that subnet (a location holds a subnet its block CONTAINS),
//! the group's `*` default member when no location holds it ("a `LocationName` with an asterisk
//! '*' can be used to create a default CIDR record", `CidrRoutingConfig$LocationName`), and, while
//! the group holds no such member, an authoritative NODATA: no error, the authority bit, an EMPTY
//! answer section and the zone's own apex `SOA` as the negative answer's authority record (RFC 2308
//! § 2.2). Neither the transport the query arrived on — a connection "decides the framing and
//! nothing else", being the same message behind RFC 1035 §4.2.2's two-byte length prefix — nor
//! WHERE the client that carried it sits changes that member: the geographic origin of a query is
//! what a geolocation or geoproximity group is answered by, never an IP-based one.
//!
//! Why it matters: a client reaches a zone's name servers through whatever carries its query — a
//! stub resolver told to use a connection, a function inside this emulator relaying a datagram, a
//! resolver that recurses for the name — and it may sit anywhere. A group that answers one carrier
//! and leaves another unanswered, or that lets the client's own place override its CIDR location,
//! leaves an IP-based name resolvable only from some clients, which looks like an outage rather
//! than a configuration error while the control plane reports the record sets created and in sync.
//!
//! The sibling suites grade WHICH member answers a datagram asked of one name server
//! ([`crate::ip_based_routing_answers`]), that every name server of the delegation agrees
//! ([`crate::ip_based_group_delegation_agreement`]), and the NODATA a group gives before it gains
//! its default member ([`crate::ip_based_default_record_fallback`]). What this one adds is the
//! CARRIER: the same group asked in a datagram, on a connection, and through the one recursion
//! step a resolver here takes for a name of this account's zones — each on behalf of a client no
//! Region is known for and of clients sitting in two Regions far apart, and each in both phases of
//! the group's membership.
//!
//! Nothing here is canned: the blocks are the ones `ChangeCidrCollection` stored, the record sets
//! are the ones `ChangeResourceRecordSets` wrote, and every answer comes back as octets off the
//! name servers `CreateHostedZone` published for the zone.

use std::net::IpAddr;
use std::sync::Arc;

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier, DNS_PORT};
use simple_dns::RCODE;
use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{change, change_collection, create_collection, PUT};
use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, escape_xml, Reply};
use crate::origin_routed_answers::{
    ipv4, name_servers, query, read_answer, served, Answered, ClientSubnet, SOA_TYPE_CODE,
};

/// The zone the group below stands in.
const ZONE: &str = "ipcarrier.example.com";

/// The name the IP-based group stands at.
const GROUP: &str = "edge.ipcarrier.example.com";

/// The TTL every member of the group is held for.
const TTL: i64 = 45;

/// The default member's `LocationName` (`CidrRoutingConfig$LocationName`).
const DEFAULT_LOCATION: &str = "*";

/// The locations the collection holds, as `(location, block)`: two blocks far apart in the address
/// space, so a row can ask from either one or from outside both.
const LOCATIONS: &[(&str, &str)] = &[("east", "192.0.2.0/24"), ("west", "198.51.100.0/24")];

/// The one address the member bound to each location answers with, and the one the default member
/// answers with — three addresses a row can tell apart, so the member that answered is named by
/// the answer itself.
const EAST_ADDRESS: &str = "198.18.0.11";
const WEST_ADDRESS: &str = "198.18.0.12";
const DEFAULT_ADDRESS: &str = "198.18.0.19";

/// How much of a connection one exchange may buffer: a DNS message cannot be longer than the two
/// octets that frame it can count, so this is the whole of one, read in one piece.
const MESSAGE_CEILING: usize = u16::MAX as usize;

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

/// Apply `changes` to the zone `zone_id` and assert the batch was accepted, which is what a client
/// does before it asks the zone's name servers.
async fn published(router: &MultiServiceRouter, case: &str, zone_id: &str, changes: &str) {
    let written: Reply = call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, Some("the IP-based group the rows ask of")),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: expected 200 from ChangeResourceRecordSets, got {} with body {}",
        written.status, written.body
    );
}

/// The collection, the zone and the published group the rows ask of.
struct Group {
    /// The router the control plane was driven through.
    router: MultiServiceRouter,
    /// The engine the register of the zone's name servers lives on.
    engine: Arc<engine::InMemoryEngine>,
    /// The CIDR collection the group's members are bound to.
    collection: String,
    /// The zone the group stands in.
    zone_id: String,
    /// The name servers the zone's own `DelegationSet` publishes.
    hosts: Vec<String>,
}

/// Create the collection and its locations, create the zone, and publish one member per location —
/// a group holding NO default member yet.
async fn published_group() -> Group {
    let (router, engine) = served();
    let collection = create_collection(&router, "ip-based-carrier").await;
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
        &create_zone_body(ZONE, "ip-based-carrier", ""),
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
        !hosts.is_empty(),
        "the create must publish the zone's name servers; body {}",
        created.body
    );
    let changes = format!(
        "{}{}",
        member(&collection, LOCATIONS[0].0, EAST_ADDRESS),
        member(&collection, LOCATIONS[1].0, WEST_ADDRESS)
    );
    published(&router, "the two mapped locations", &zone_id, &changes).await;
    Group {
        router,
        engine,
        collection,
        zone_id,
        hosts,
    }
}

/// The address the name server published under `host` answers DNS at, as a client following the
/// zone's delegation resolves it.
fn server_address(plane: &AuthoritativeDnsPlane, host: &str) -> IpAddr {
    let addresses = plane.name_server_addresses(host);
    let address = *addresses
        .first()
        .unwrap_or_else(|| panic!("the published name server {host:?} must resolve to an address"));
    assert!(
        plane.answers_at(address, DNS_PORT),
        "{host:?} must answer DNS at {address} on port {DNS_PORT}"
    );
    address
}

/// What CARRIES one query to the zone's name servers.
#[derive(Debug, Clone, Copy)]
enum Carrier {
    /// One datagram to the address the published name server answers at.
    Datagram,
    /// One message on a connection to that same address, behind the two-byte length prefix RFC
    /// 1035 §4.2.2 frames it with.
    Connection,
    /// The one recursion step a resolver inside this emulator takes for a name of this account's
    /// zones: it follows the name's delegation and asks the client's own question there.
    Recursion,
}

/// Every carrier a row is asked over.
const CARRIERS: &[Carrier] = &[Carrier::Datagram, Carrier::Connection, Carrier::Recursion];

/// Where the client that carried the query sits: a client no Region is known for, and clients in
/// two Regions far apart — which is what a geographically routed group is answered by and what an
/// IP-based one must ignore.
const VANTAGES: &[(&str, Option<&str>)] = &[
    ("a client no Region is known for", None),
    ("a client in eu-west-1", Some("eu-west-1")),
    ("a client in ap-southeast-2", Some("ap-southeast-2")),
];

/// Ask `message` on ONE connection to the name server at `address`, framed as RFC 1035 §4.2.2
/// frames it, and answer the octets that came back.
async fn on_one_connection(
    plane: &AuthoritativeDnsPlane,
    case: &str,
    address: IpAddr,
    from: &Querier,
    message: &[u8],
) -> Vec<u8> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let (mut client, mut server) = tokio::io::duplex(MESSAGE_CEILING);
    let carried = {
        let plane = plane.clone();
        let from = from.clone();
        tokio::spawn(async move {
            plane
                .carry_connection(address, DNS_PORT, &from, &mut server)
                .await;
        })
    };

    let length = u16::try_from(message.len()).expect("a query shorter than its own framing");
    client
        .write_all(&length.to_be_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the prefix must be sent: {error}"));
    client
        .write_all(message)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the query must be sent: {error}"));
    client
        .flush()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the query must be flushed: {error}"));

    let mut prefix = [0_u8; 2];
    client.read_exact(&mut prefix).await.unwrap_or_else(|error| {
        panic!("case {case:?}: the server must answer on the connection it was asked on: {error}")
    });
    let stated = usize::from(u16::from_be_bytes(prefix));
    let mut answered = vec![0_u8; stated];
    client
        .read_exact(&mut answered)
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the answer must be as long as its prefix states: {error}")
        });

    // The client closes the connection, which is the end of file the carrier reports.
    drop(client);
    carried
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the carrier must finish: {error}"));
    answered
}

/// One exchange with the zone's name servers, carried as `carrier` carries it on behalf of `from`.
async fn exchanged(
    plane: &AuthoritativeDnsPlane,
    case: &str,
    carrier: Carrier,
    address: IpAddr,
    subnet: Option<ClientSubnet>,
    from: &Querier,
) -> Answered {
    let message = query(GROUP, subnet);
    let reply = match carrier {
        Carrier::Datagram => plane
            .reply(address, DNS_PORT, &message, from)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the server at {address} must answer the datagram")
            }),
        Carrier::Connection => on_one_connection(plane, case, address, from, &message).await,
        Carrier::Recursion => plane
            .recursed_reply(GROUP, &message, from)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the zone {GROUP:?} is delegated to must answer the query")
            }),
    };
    read_answer(case, &reply)
}

/// Assert one answer: no error, the authority bit, the exact addresses, the apex `SOA` a NODATA
/// answer carries and an answered query does not, and the query's own client subnet echoed back.
fn assert_answer(
    case: &str,
    answered: &Answered,
    expected: &[&str],
    subnet: Option<ClientSubnet>,
) {
    assert_eq!(
        answered.code,
        RCODE::NoError,
        "case {case:?}: a query for a name the zone holds is answered without error, never a name \
         error, got {answered:?}"
    );
    assert!(
        answered.authoritative,
        "case {case:?}: the zone's own name server answers with authority, got {answered:?}"
    );
    let expected: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
    assert_eq!(
        answered.addresses, expected,
        "case {case:?}: expected the answer section to hold {expected:?}, got {answered:?}"
    );
    let soa: Vec<String> = answered
        .authority
        .iter()
        .filter(|(_name, record_type)| *record_type == SOA_TYPE_CODE)
        .map(|(name, _record_type)| name.clone())
        .collect();
    let expected_soa: Vec<String> = if expected.is_empty() {
        vec![ZONE.to_string()]
    } else {
        Vec::new()
    };
    assert_eq!(
        soa, expected_soa,
        "case {case:?}: expected the authority section to hold the SOA of {expected_soa:?}, got \
         {answered:?}"
    );
    // "The FAMILY, SOURCE PREFIX-LENGTH, and ADDRESS … MUST match the request" (RFC 7871 § 7.3),
    // which is how the resolver reads that the server placed the very subnet it passed on — and a
    // query that stated none is answered without the option.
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

/// One row: the case, the client subnet the query states, the answer due while the group holds no
/// default member, and the answer due once it holds one.
struct Row {
    case: &'static str,
    subnet: Option<ClientSubnet>,
    without_default: &'static [&'static str],
    with_default: &'static [&'static str],
}

/// The rows span what the rule generalises over: which location holds the subnet (both of them),
/// how the subnet sits against a block (equal to it, narrower than it, wider than it and so
/// reaching outside), a subnet in no block at all, and a query stating no client subnet.
const ROWS: &[Row] = &[
    Row {
        case: "a client subnet equal to the east location's block",
        subnet: ipv4(24, &[192, 0, 2]),
        without_default: &[EAST_ADDRESS],
        with_default: &[EAST_ADDRESS],
    },
    Row {
        case: "a single address inside the east location's block",
        subnet: ipv4(32, &[192, 0, 2, 44]),
        without_default: &[EAST_ADDRESS],
        with_default: &[EAST_ADDRESS],
    },
    Row {
        case: "a client subnet inside the west location's block",
        subnet: ipv4(26, &[198, 51, 100, 64]),
        without_default: &[WEST_ADDRESS],
        with_default: &[WEST_ADDRESS],
    },
    Row {
        case: "a client subnet wider than the east block, reaching outside it",
        subnet: ipv4(23, &[192, 0, 2]),
        without_default: &[],
        with_default: &[DEFAULT_ADDRESS],
    },
    Row {
        case: "a client subnet in no location of the collection",
        subnet: ipv4(24, &[203, 0, 113]),
        without_default: &[],
        with_default: &[DEFAULT_ADDRESS],
    },
    Row {
        case: "a query stating no client subnet at all",
        subnet: None,
        without_default: &[],
        with_default: &[DEFAULT_ADDRESS],
    },
];

#[tokio::test]
async fn an_ip_based_group_answers_the_same_member_on_every_carrier_and_from_every_vantage() {
    let group = published_group().await;
    let plane = name_servers(&group.engine);
    let address = server_address(&plane, &group.hosts[0]);

    // While the group holds no `*` member, a subnet no location holds is answered NODATA — the
    // name exists and this client has no data at it — and a subnet a location holds is answered
    // from that location, whichever carrier asked and wherever the client sits.
    for row in ROWS {
        for carrier in CARRIERS {
            for (vantage, region) in VANTAGES {
                let from = match region {
                    Some(region) => Querier::in_region(region),
                    None => Querier::nowhere(),
                };
                let case = format!(
                    "{} over {carrier:?} from {vantage} (no default member yet)",
                    row.case
                );
                let answered =
                    exchanged(&plane, &case, *carrier, address, row.subnet, &from).await;
                assert_answer(&case, &answered, row.without_default, row.subnet);
            }
        }
    }

    // Create the default member at the SAME name and type.
    published(
        &group.router,
        "the default member",
        &group.zone_id,
        &member(&group.collection, DEFAULT_LOCATION, DEFAULT_ADDRESS),
    )
    .await;

    // Now every query no location holds is answered from the default — with no negative-answer
    // SOA, since the name does have data for this client — while the locations answer as before,
    // again over every carrier and from every vantage.
    for row in ROWS {
        for carrier in CARRIERS {
            for (vantage, region) in VANTAGES {
                let from = match region {
                    Some(region) => Querier::in_region(region),
                    None => Querier::nowhere(),
                };
                let case = format!(
                    "{} over {carrier:?} from {vantage} (the default member created)",
                    row.case
                );
                let answered =
                    exchanged(&plane, &case, *carrier, address, row.subnet, &from).await;
                assert_answer(&case, &answered, row.with_default, row.subnet);
            }
        }
    }
}
