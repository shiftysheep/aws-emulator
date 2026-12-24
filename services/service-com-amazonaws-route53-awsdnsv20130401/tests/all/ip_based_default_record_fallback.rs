// SPDX-License-Identifier: CC0-1.0

//! What an IP-BASED (CIDR) routing group answers a query from a subnet NO location of its
//! collection holds, before and after the group gains its `*` default member.
//!
//! RULE: a query carrying an EDNS(0) client subnet (RFC 7871 § 6) is answered from the member of
//! the group whose CIDR location holds that subnet; a subnet no location holds is answered from
//! the group's default member ("a `LocationName` with an asterisk '*' can be used to create a
//! default CIDR record"), and — while the group holds no such member — with NODATA: no error, the
//! authority bit set, an empty answer section and the zone's own apex `SOA` as the negative
//! answer's authority record (RFC 2308 § 2.2), never a sibling location's data and never a name
//! error. Adding or removing the default member changes only the answers no location holds: a
//! subnet a location does hold keeps that location's own data.
//!
//! The sibling suite [`crate::ip_based_routing_answers`] grades the groups as published; this one
//! grades the SAME group across a change of its membership, which is the part of the rule a group
//! built once cannot show: the NODATA that is due while no default exists, the default answer due
//! once one is created at the same name and type, and the untouched answers of the locations
//! beside it.
//!
//! Nothing here is canned: the blocks are the ones `ChangeCidrCollection` stored, the record sets
//! are the ones `ChangeResourceRecordSets` wrote, and every answer comes back over the wire from
//! the name servers `CreateHostedZone` published for the zone.

use std::sync::Arc;

use service_common::authoritative_dns::Querier;
use simple_dns::RCODE;
use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{change, change_collection, create_collection, PUT};
use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, escape_xml, Reply};
use crate::origin_routed_answers::{
    asked, ipv4, name_servers, served, Answered, ClientSubnet, SOA_TYPE_CODE,
};

/// The zone the group below stands in.
const ZONE: &str = "ipfallback.example.com";

/// The name the IP-based group stands at.
const GROUP: &str = "edge.ipfallback.example.com";

/// The status `GetChange` reports for a change batch this service already answers with
/// ("INSYNC indicates that the changes have propagated to all Route 53 DNS servers").
const STATUS_INSYNC: &str = "INSYNC";

/// The TTL every record set this suite publishes is held for.
const TTL: i64 = 30;

/// The default member's `LocationName`: "a `LocationName` with an asterisk '*' can be used to
/// create a default CIDR record" (`CidrRoutingConfig$LocationName`).
const DEFAULT_LOCATION: &str = "*";

/// The locations the collection holds, as `(location, block)`: two blocks far apart in the
/// address space, so a row can ask from either one or from outside both.
const LOCATIONS: &[(&str, &str)] = &[("east", "192.0.2.0/24"), ("west", "198.51.100.0/24")];

/// The one address the member bound to the first location of [`LOCATIONS`] answers with, the
/// one the member bound to its second location answers with, and the one the default member
/// answers with — three addresses a row can tell apart, so the member that answered is named by
/// the answer itself.
const EAST_ADDRESS: &str = "198.18.0.10";
const WEST_ADDRESS: &str = "198.18.0.20";
const DEFAULT_ADDRESS: &str = "198.18.0.30";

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
        read.status, 200,
        "case {case:?}: expected 200 from GetChange, got {} with body {}",
        read.status, read.body
    );
    assert_eq!(
        read.first("ChangeInfo/Status"),
        Some(STATUS_INSYNC),
        "case {case:?}: the batch the zone already answers with is propagated; body {}",
        read.body
    );
}

/// Create the collection and the zone, publish the two location members, and answer the router,
/// the engine the name servers are registered on, the collection id, the zone id and the hosts the
/// zone was delegated to.
struct Group {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    collection: String,
    zone_id: String,
    hosts: Vec<String>,
}

async fn published_group() -> Group {
    let (router, engine) = served();
    let collection = create_collection(&router, "ip-based-fallback").await;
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
        &create_zone_body(ZONE, "ip-based-fallback", ""),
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

/// Assert one answer: no error, the authority bit, the exact addresses, and the apex `SOA` a
/// NODATA answer carries — which an answered query must NOT carry.
fn assert_answer(case: &str, answered: &Answered, expected: &[&str]) {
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

/// One row: the case, the client subnet the query states, the answer due while the group holds no
/// default member, and the answer due once it holds one.
type Row = (
    &'static str,
    Option<ClientSubnet>,
    &'static [&'static str],
    &'static [&'static str],
);

/// The rows span what the rule generalises over: which location holds the subnet (both of them),
/// how the subnet sits against a block (equal to it, narrower than it, wider than it and so
/// reaching outside), a subnet in no block at all, and a query stating no client subnet.
const ROWS: &[Row] = &[
    (
        "a client subnet equal to the east location's block",
        ipv4(24, &[192, 0, 2]),
        &[EAST_ADDRESS],
        &[EAST_ADDRESS],
    ),
    (
        "a single address inside the east location's block",
        ipv4(32, &[192, 0, 2, 44]),
        &[EAST_ADDRESS],
        &[EAST_ADDRESS],
    ),
    (
        "a client subnet inside the west location's block",
        ipv4(26, &[198, 51, 100, 64]),
        &[WEST_ADDRESS],
        &[WEST_ADDRESS],
    ),
    (
        "a client subnet in no location of the collection",
        ipv4(24, &[203, 0, 113]),
        &[],
        &[DEFAULT_ADDRESS],
    ),
    (
        "a client subnet wider than the east block, reaching outside it",
        ipv4(23, &[192, 0, 2]),
        &[],
        &[DEFAULT_ADDRESS],
    ),
    (
        "a client subnet neighbouring the east block without meeting it",
        ipv4(24, &[192, 0, 3]),
        &[],
        &[DEFAULT_ADDRESS],
    ),
    (
        "a query stating no client subnet at all",
        None,
        &[],
        &[DEFAULT_ADDRESS],
    ),
];

#[tokio::test]
async fn a_cidr_group_answers_nodata_until_its_default_record_exists_and_the_default_after() {
    let group = published_group().await;
    let plane = name_servers(&group.engine);
    let host = &group.hosts[0];

    // While the group holds no `*` member, a subnet no location holds is answered NODATA — the
    // name exists, this client has no data at it — and a subnet a location holds is answered from
    // that location.
    for (case, subnet, without_default, _with_default) in ROWS {
        let case = format!("{case} (no default member yet)");
        let answered = asked(&plane, &case, host, GROUP, *subnet, &Querier::nowhere());
        assert_answer(&case, &answered, without_default);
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
    // SOA, since the name does have data for this client — while the locations answer as before.
    for (case, subnet, _without_default, with_default) in ROWS {
        let case = format!("{case} (the default member created)");
        let answered = asked(&plane, &case, host, GROUP, *subnet, &Querier::nowhere());
        assert_answer(&case, &answered, with_default);
    }
}
