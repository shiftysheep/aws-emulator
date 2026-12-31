// SPDX-License-Identifier: CC0-1.0

//! What a zone's own name servers answer a query at a name an AZ-AFFINITY group stands at.
//!
//! RULE, from `AZAffinity`'s own documentation: "A query matches a location when Route 53 VPC
//! Resolver reports that the query came from an Availability Zone (AZ) in that location. If
//! Route 53 doesn't know which AZ a query came from, the query matches only the record for
//! the `Global` location type" — and `LocationType` closes with what that leaves: "We
//! recommend that you create a record for the `Global` location type so that every query gets
//! an answer. Route 53 responds with it when a query matches no more specific record…
//! Without a `Global` record, Route 53 returns a 'no answer' response to queries that don't
//! match any other record."
//!
//! A query carried to a public zone's name server states no Availability Zone — nothing on
//! the wire does — so every query here is one Route 53 cannot place in an AZ: a group that
//! holds a `Global` record is answered with it, and a group that holds none answers NODATA,
//! the NOERROR/no-answer reply RFC 2308 § 2.2 defines, carrying the zone's own `SOA` in the
//! authority section so a resolver can cache the absence.
//!
//! The rows span what the rule generalises over: the location types the group's members name
//! (an Availability Zone, a Zone Group, a Region, a partition, and `Global`), how many
//! members stand at the name, where the `Global` member sits in the group, the record type,
//! and the vantage the query is carried from (a querier in a Region, a querier in another,
//! and one no Region is stated for) — each of which leaves the query unplaced in an AZ.
//!
//! Nothing here is canned: the answers are read off the record sets
//! `ChangeResourceRecordSets` wrote, through the name servers `CreateHostedZone` published.

use std::sync::Arc;

use service_common::authoritative_dns::Querier;
use simple_dns::RCODE;

use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, Reply};
use crate::origin_routed_answers::{asked, name_servers, served, SOA_TYPE_CODE};

/// The zone every row below asks inside.
const ZONE: &str = "az-affinity.example.com";

/// The TTL every record set this suite publishes is held for.
const PUBLISHED_TTL: i64 = 60;

/// One member of an AZ-affinity group, as a change batch states it.
struct Member {
    /// The name the group stands at, inside [`ZONE`].
    name: &'static str,
    /// `SetIdentifier`, unique among the group's members.
    identifier: &'static str,
    /// `AZAffinity$LocationType` — one of the five the model names, from most to least
    /// specific: `AvailabilityZone`, `AvailabilityZoneGroup`, `Region`, `Partition`,
    /// `Global`.
    location_type: &'static str,
    /// `AZAffinity$LocationId`, "specified in lowercase, in the format that corresponds to
    /// `LocationType`".
    location_id: &'static str,
    /// The one address the member answers with.
    address: &'static str,
}

/// Every record set this suite publishes: four names, each holding a different slice of the
/// location types, two of them with a `Global` member and two without.
const PUBLISHED: &[Member] = &[
    // A name holding ONE Region member and nothing else: a query no AZ is reported for
    // matches no member of it.
    Member {
        name: "regional.az-affinity.example.com",
        identifier: "oregon",
        location_type: "Region",
        location_id: "us-west-2",
        address: "192.0.2.71",
    },
    // The same shape with a `Global` member beside it, which every query matches.
    Member {
        name: "global.az-affinity.example.com",
        identifier: "oregon",
        location_type: "Region",
        location_id: "us-west-2",
        address: "192.0.2.81",
    },
    Member {
        name: "global.az-affinity.example.com",
        identifier: "everywhere",
        location_type: "Global",
        location_id: "global",
        address: "192.0.2.82",
    },
    // A name holding the three MORE specific location types and no `Global` one.
    Member {
        name: "specific.az-affinity.example.com",
        identifier: "one-zone",
        location_type: "AvailabilityZone",
        location_id: "usw2-az1",
        address: "192.0.2.91",
    },
    Member {
        name: "specific.az-affinity.example.com",
        identifier: "one-group",
        location_type: "AvailabilityZoneGroup",
        location_id: "us-west-2-zg-1",
        address: "192.0.2.92",
    },
    Member {
        name: "specific.az-affinity.example.com",
        identifier: "one-partition",
        location_type: "Partition",
        location_id: "aws",
        address: "192.0.2.93",
    },
    // A name whose `Global` member stands LAST in the group's own order, after three more
    // specific ones: the order the group is held in is no part of the rule.
    Member {
        name: "mixed.az-affinity.example.com",
        identifier: "a-zone",
        location_type: "AvailabilityZone",
        location_id: "use1-az2",
        address: "192.0.2.101",
    },
    Member {
        name: "mixed.az-affinity.example.com",
        identifier: "b-region",
        location_type: "Region",
        location_id: "eu-west-1",
        address: "192.0.2.102",
    },
    Member {
        name: "mixed.az-affinity.example.com",
        identifier: "z-global",
        location_type: "Global",
        location_id: "global",
        address: "192.0.2.103",
    },
];

/// Create [`ZONE`], publish [`PUBLISHED`] into it, and hand back the router it was created
/// through, the engine the name-server register lives on, the hosts the zone was delegated
/// to and the zone's own id.
async fn published_zone() -> (
    smithy_server_runtime::MultiServiceRouter,
    Arc<engine::InMemoryEngine>,
    Vec<String>,
    String,
) {
    let (router, engine) = served();
    let reply: Reply = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "az-affinity-answers", ""),
    )
    .await;
    assert_eq!(
        reply.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        reply.status, reply.body
    );
    let zone_id = reply
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", reply.body))
        .trim_start_matches("/hostedzone/")
        .to_string();
    let hosts: Vec<String> = reply
        .all("DelegationSet/NameServers/NameServer")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !hosts.is_empty(),
        "the create must publish the zone's name servers; body {}",
        reply.body
    );
    let changes: String = PUBLISHED
        .iter()
        .map(|member| {
            format!(
                "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
                 <SetIdentifier>{}</SetIdentifier><AZAffinity><LocationType>{}</LocationType>\
                 <LocationId>{}</LocationId></AZAffinity><TTL>{PUBLISHED_TTL}</TTL>\
                 <ResourceRecords><ResourceRecord><Value>{}</Value></ResourceRecord>\
                 </ResourceRecords></ResourceRecordSet></Change>",
                member.name,
                member.identifier,
                member.location_type,
                member.location_id,
                member.address
            )
        })
        .collect();
    let written = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&changes, Some("the AZ-affinity groups the rows ask of")),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "publishing the AZ-affinity groups: expected 200, got {} with body {}",
        written.status, written.body
    );
    (router, engine, hosts, zone_id)
}

#[tokio::test]
async fn an_az_affinity_group_answers_a_query_no_zone_is_reported_for_from_its_global_record() {
    // The rule: a query Route 53 cannot place in an Availability Zone matches only the
    // `Global` record of the group — so a group holding one answers with it whatever more
    // specific members stand beside it, and a group holding none answers NODATA with the
    // zone's own SOA. The rows cross the published names with the vantages a query can be
    // carried from, none of which places it in an Availability Zone.
    let (_router, engine, hosts, _zone_id) = published_zone().await;
    let plane = name_servers(&engine);
    let host = &hosts[0];

    // (case, the name asked about, the addresses the answer carries)
    let names: &[(&str, &str, &[&str])] = &[
        (
            "a name holding one Region member and no Global one",
            "regional.az-affinity.example.com",
            &[],
        ),
        (
            "a name holding a Region member and a Global one",
            "global.az-affinity.example.com",
            &["192.0.2.82"],
        ),
        (
            "a name holding the three more specific location types and no Global one",
            "specific.az-affinity.example.com",
            &[],
        ),
        (
            "a name whose Global member stands last in the group",
            "mixed.az-affinity.example.com",
            &["192.0.2.103"],
        ),
    ];
    // The vantages: a query carried for a querier in a Region, in another Region, and for one
    // no Region is stated for. None of them reports the Availability Zone a query came from,
    // which is what the location types are matched against.
    let vantages: &[(&str, Querier)] = &[
        ("a querier in the Region one member names", Querier::in_region("us-west-2")),
        ("a querier in another Region", Querier::in_region("eu-west-1")),
        ("a querier no Region is stated for", Querier::nowhere()),
    ];

    for (name_case, name, expected) in names {
        for (vantage_case, from) in vantages {
            let case = format!("{name_case}, asked by {vantage_case}");
            let answered = asked(&plane, &case, host, name, None, from);
            assert_eq!(
                answered.code,
                RCODE::NoError,
                "case {case:?}: a query inside the zone is answered without error, got \
                 {answered:?}"
            );
            assert!(
                answered.authoritative,
                "case {case:?}: the zone's own name server answers with authority, got \
                 {answered:?}"
            );
            let expected: Vec<String> =
                expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                answered.addresses, expected,
                "case {case:?}: expected the answer {expected:?}, got {answered:?}"
            );
            // A group that matches no record answers NODATA, which carries the zone's own
            // `SOA` so a resolver can cache the absence (RFC 2308 § 2.2).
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
                "case {case:?}: expected the authority section to hold {expected_soa:?}, got \
                 {answered:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_global_record_answers_as_soon_as_the_group_holds_one() {
    // The same rule read as a CHANGE: the name that answered nothing answers its `Global`
    // record the moment a change batch writes one there, and nothing else about the group
    // moved — which is what makes the empty answer above the absence of that record rather
    // than a name the zone holds nothing at.
    let (router, engine, hosts, zone_id) = published_zone().await;
    let plane = name_servers(&engine);
    let host = &hosts[0];
    let name = "regional.az-affinity.example.com";

    let before = asked(
        &plane,
        "before the Global record",
        host,
        name,
        None,
        &Querier::nowhere(),
    );
    assert!(
        before.addresses.is_empty(),
        "the group holds no Global record yet, so the query gets no answer, got {before:?}"
    );

    let written = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(
            &format!(
                "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{name}</Name>\
                 <Type>A</Type><SetIdentifier>fallback</SetIdentifier><AZAffinity>\
                 <LocationType>Global</LocationType><LocationId>global</LocationId></AZAffinity>\
                 <TTL>{PUBLISHED_TTL}</TTL><ResourceRecords>\
                 <ResourceRecord><Value>192.0.2.72</Value></ResourceRecord></ResourceRecords>\
                 </ResourceRecordSet></Change>"
            ),
            None,
        ),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "expected 200 writing the Global member, got {} with body {}",
        written.status, written.body
    );

    let after = asked(
        &plane,
        "after the Global record",
        host,
        name,
        None,
        &Querier::nowhere(),
    );
    assert_eq!(
        after.addresses,
        vec!["192.0.2.72".to_string()],
        "the Global record answers the query the group could not match before, got {after:?}"
    );
}
