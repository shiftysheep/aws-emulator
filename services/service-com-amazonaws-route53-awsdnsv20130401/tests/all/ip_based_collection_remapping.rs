// SPDX-License-Identifier: CC0-1.0

//! What an IP-BASED (CIDR) routing group answers an EDNS(0)-client-subnet query with while the
//! COLLECTION its members are bound to is re-mapped under them.
//!
//! RULE: a query carrying an EDNS(0) client subnet (RFC 7871 § 6) is answered from the member of
//! the group whose CIDR location holds that subnet in the collection AS IT STANDS when the query
//! is carried — a location holds a subnet one of its blocks CONTAINS — so moving a block between
//! locations, adding one or taking one away re-routes the queries that block decides and no
//! others, with no change to the record sets themselves. A subnet no location holds is answered
//! from the group's default member ("a `LocationName` with an asterisk '*' can be used to create a
//! default CIDR record", `CidrRoutingConfig$LocationName`) and, while the group holds no such
//! member, with an authoritative NODATA: no error, the authority bit, an EMPTY answer section and
//! the zone's own apex `SOA` as the negative answer's authority record (RFC 2308 § 2.2) — never a
//! name error, never a sibling location's data and never silence. A location that does hold the
//! subnet answers it even once the default member exists.
//!
//! Why it matters: `ChangeCidrCollection` exists so a client can "move one or more CIDR blocks
//! from one location to another in one transaction, without downtime". A responder that read the
//! mapping once, when the record sets were written, would keep answering from the location a block
//! used to be in — the record sets and the collection would then disagree, and the move a client
//! made to shift traffic would do nothing at all.
//!
//! The sibling suites grade the group as PUBLISHED: which member answers a datagram
//! ([`crate::ip_based_routing_answers`]), that every name server of the delegation agrees
//! ([`crate::ip_based_group_delegation_agreement`]), the NODATA due before the default member
//! exists ([`crate::ip_based_default_record_fallback`]) and that the carrier and the client's own
//! vantage change nothing ([`crate::ip_based_answer_carrier_and_vantage`]). What this one adds is
//! the other side of the same mapping: the COLLECTION changing while the record sets stand still.
//!
//! Nothing here is canned: the blocks are the ones `ChangeCidrCollection` stored, the record sets
//! are the ones `ChangeResourceRecordSets` wrote, and every answer comes back over the wire from
//! the name servers `CreateHostedZone` published for the zone.

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier};
use simple_dns::RCODE;
use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{
    change, change_collection, create_collection, DELETE_IF_EXISTS, PUT,
};
use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, escape_xml, Reply};
use crate::origin_routed_answers::{
    asked, ipv4, name_servers, served, Answered, ClientSubnet, SOA_TYPE_CODE,
};

/// The zone the group below stands in.
const ZONE: &str = "ipremap.example.com";

/// The name the IP-based group stands at.
const GROUP: &str = "edge.ipremap.example.com";

/// The status `GetChange` reports for a change batch this service already answers with
/// ("INSYNC indicates that the changes have propagated to all Route 53 DNS servers").
const STATUS_INSYNC: &str = "INSYNC";

/// The TTL every record set this suite publishes is held for.
const TTL: i64 = 30;

/// The two locations the group's members are bound to, and the default member's own
/// `LocationName` (`CidrRoutingConfig$LocationName`).
const EAST: &str = "east";
const WEST: &str = "west";
const DEFAULT_LOCATION: &str = "*";

/// The blocks the rows move between those locations: two of the shared address space (RFC 6598)
/// and one documentation block (RFC 5737), all three far enough apart that no one of them holds
/// another.
const BLOCK_EAST: &str = "100.64.1.0/24";
const BLOCK_WEST: &str = "100.64.2.0/24";
const BLOCK_SPARE: &str = "203.0.113.0/24";

/// The one address the member bound to each location answers with, and the one the default member
/// answers with — three addresses a row can tell apart, so the member that answered is named by
/// the answer itself.
const EAST_ADDRESS: &str = "198.18.2.10";
const WEST_ADDRESS: &str = "198.18.2.20";
const DEFAULT_ADDRESS: &str = "198.18.2.30";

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

/// Apply `changes` to the zone `zone_id` and assert the batch was accepted and is reported
/// propagated, which is what a client waits for before it asks the zone's name servers.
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
    let change_id = written
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the batch must answer a ChangeInfo Id; body {}",
                written.body
            )
        })
        .trim_start_matches("/change/")
        .to_string();
    let read = call(router, "GET", &format!("/2013-04-01/change/{change_id}"), "").await;
    assert_eq!(
        read.first("ChangeInfo/Status"),
        Some(STATUS_INSYNC),
        "case {case:?}: the batch the zone already answers with is propagated; body {}",
        read.body
    );
}

/// Apply `changes` to the CIDR collection `collection` and assert the change was applied, which is
/// what re-maps the address space under a group that stands unchanged.
async fn remapped(router: &MultiServiceRouter, collection: &str, case: &str, changes: &str) {
    let applied = change_collection(router, collection, None, changes).await;
    assert_eq!(
        applied.status, 200,
        "case {case:?}: expected 200 from ChangeCidrCollection, got {} with body {}",
        applied.status, applied.body
    );
}

/// The collection, the zone and the published group the rows ask of.
struct Group {
    /// The router the control plane is driven through.
    router: MultiServiceRouter,
    /// The name servers the zone's own `DelegationSet` publishes, as a client reaches them.
    plane: AuthoritativeDnsPlane,
    /// The CIDR collection the group's members are bound to.
    collection: String,
    /// The zone the group stands in.
    zone_id: String,
    /// The first name server the zone was delegated to.
    host: String,
}

/// Create the collection with one block per location, create the zone, and publish one member per
/// location — a group holding NO default member yet.
async fn published_group() -> Group {
    let (router, engine) = served();
    let collection = create_collection(&router, "ip-based-remapping").await;
    for (location, block) in [(EAST, BLOCK_EAST), (WEST, BLOCK_WEST)] {
        remapped(
            &router,
            &collection,
            &format!("putting {block} into {location}"),
            &change(location, PUT, &[block]),
        )
        .await;
    }
    let created: Reply = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "ip-based-remapping", ""),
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
    let host = created
        .all("DelegationSet/NameServers/NameServer")
        .first()
        .unwrap_or_else(|| {
            panic!(
                "the create must publish the zone's name servers; body {}",
                created.body
            )
        })
        .to_string();
    let changes = format!(
        "{}{}",
        member(&collection, EAST, EAST_ADDRESS),
        member(&collection, WEST, WEST_ADDRESS)
    );
    published(&router, "the two mapped locations", &zone_id, &changes).await;
    let plane = name_servers(&engine);
    Group {
        router,
        plane,
        collection,
        zone_id,
        host,
    }
}

/// Assert one answer: no error, the authority bit, the exact addresses, and the apex `SOA` a
/// NODATA answer carries — which an answered query must NOT carry.
fn assert_answer(case: &str, answered: &Answered, expected: &[&str]) {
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
}

/// The client subnets every phase below is graded over: one equal to the block the rows move, a
/// single address inside that block, one inside the block that never moves, one in a block the
/// collection only holds for part of the run, and a query stating no client subnet at all.
const SUBNETS: &[(&str, Option<ClientSubnet>)] = &[
    ("a client subnet equal to the block that moves", ipv4(24, &[100, 64, 1])),
    ("a single address inside the block that moves", ipv4(32, &[100, 64, 1, 77])),
    ("a client subnet inside the block that stays", ipv4(26, &[100, 64, 2, 64])),
    ("a client subnet inside the spare block", ipv4(24, &[203, 0, 113])),
    ("a query stating no client subnet at all", None),
];

/// What the group answers each of [`SUBNETS`] with once the collection is mapped as `case` says.
struct Phase {
    /// What was done to the collection or to the group before this phase is graded.
    case: &'static str,
    /// The addresses due for each entry of [`SUBNETS`], in that same order.
    expected: &'static [&'static [&'static str]],
}

/// The group as published: each location holds its own block, and the group holds no default
/// member, so every subnet no location holds is NODATA.
const AS_PUBLISHED: Phase = Phase {
    case: "the collection as published",
    expected: &[&[EAST_ADDRESS], &[EAST_ADDRESS], &[WEST_ADDRESS], &[], &[]],
};

/// The block that moves is now the WEST location's, so the subnets it holds are answered from the
/// west member although no record set changed.
const MOVED: Phase = Phase {
    case: "the east block moved into the west location in one transaction",
    expected: &[&[WEST_ADDRESS], &[WEST_ADDRESS], &[WEST_ADDRESS], &[], &[]],
};

/// The east location, left holding nothing by the move, gains the spare block: the subnet inside
/// it is answered from the east member from then on.
const WIDENED: Phase = Phase {
    case: "the spare block put into the east location",
    expected: &[
        &[WEST_ADDRESS],
        &[WEST_ADDRESS],
        &[WEST_ADDRESS],
        &[EAST_ADDRESS],
        &[],
    ],
};

/// Every block taken out again: no location holds any subnet, and the group still holds no default
/// member, so every query is the authoritative NODATA.
const EMPTIED: Phase = Phase {
    case: "every block taken out of the collection",
    expected: &[&[], &[], &[], &[], &[]],
};

/// The default member created at the same name and type: every query no location holds is answered
/// from it, and carries no negative-answer apex `SOA`.
const DEFAULTED: Phase = Phase {
    case: "the default member created while no location holds a block",
    expected: &[
        &[DEFAULT_ADDRESS],
        &[DEFAULT_ADDRESS],
        &[DEFAULT_ADDRESS],
        &[DEFAULT_ADDRESS],
        &[DEFAULT_ADDRESS],
    ],
};

/// The block that moves put back where it started: the location that holds a subnet answers it
/// again, and only the queries no location holds fall to the default.
const RESTORED: Phase = Phase {
    case: "the east block put back into the east location beside the default member",
    expected: &[
        &[EAST_ADDRESS],
        &[EAST_ADDRESS],
        &[DEFAULT_ADDRESS],
        &[DEFAULT_ADDRESS],
        &[DEFAULT_ADDRESS],
    ],
};

/// Grade every entry of [`SUBNETS`] against `phase`, asking the zone's own name server over the
/// wire.
fn graded(group: &Group, phase: &Phase) {
    assert_eq!(
        phase.expected.len(),
        SUBNETS.len(),
        "phase {:?} must state one answer per client subnet",
        phase.case
    );
    for ((subnet_case, subnet), expected) in SUBNETS.iter().zip(phase.expected) {
        let case = format!("{subnet_case}, with {}", phase.case);
        let answered = asked(
            &group.plane,
            &case,
            &group.host,
            GROUP,
            *subnet,
            &Querier::nowhere(),
        );
        assert_answer(&case, &answered, expected);
    }
}

#[tokio::test]
async fn an_ip_based_group_answers_from_the_collection_as_it_stands_when_the_query_is_carried() {
    let group = published_group().await;
    graded(&group, &AS_PUBLISHED);

    // The move `ChangeCidrCollection` documents — "move one or more CIDR blocks from one location
    // to another in one transaction" — with the record sets left exactly as they were.
    remapped(
        &group.router,
        &group.collection,
        MOVED.case,
        &format!(
            "{}{}",
            change(EAST, DELETE_IF_EXISTS, &[BLOCK_EAST]),
            change(WEST, PUT, &[BLOCK_EAST])
        ),
    )
    .await;
    graded(&group, &MOVED);

    // A block put into a location that was left holding none.
    remapped(
        &group.router,
        &group.collection,
        WIDENED.case,
        &change(EAST, PUT, &[BLOCK_SPARE]),
    )
    .await;
    graded(&group, &WIDENED);

    // Every block taken out again, which leaves no location holding any subnet at all.
    remapped(
        &group.router,
        &group.collection,
        EMPTIED.case,
        &format!(
            "{}{}",
            change(EAST, DELETE_IF_EXISTS, &[BLOCK_SPARE]),
            change(WEST, DELETE_IF_EXISTS, &[BLOCK_EAST, BLOCK_WEST])
        ),
    )
    .await;
    graded(&group, &EMPTIED);

    // The default member, created at the SAME name and type as the two location members.
    published(
        &group.router,
        DEFAULTED.case,
        &group.zone_id,
        &member(&group.collection, DEFAULT_LOCATION, DEFAULT_ADDRESS),
    )
    .await;
    graded(&group, &DEFAULTED);

    // And a location that holds the subnet again answers it, default member or not.
    remapped(
        &group.router,
        &group.collection,
        RESTORED.case,
        &change(EAST, PUT, &[BLOCK_EAST]),
    )
    .await;
    graded(&group, &RESTORED);
}
