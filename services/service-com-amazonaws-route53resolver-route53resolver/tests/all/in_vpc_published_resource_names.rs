// SPDX-License-Identifier: CC0-1.0

//! What the in-VPC Resolver data plane answers for a name a SERVICE of this emulator published for
//! one of its own resources.
//!
//! RULE: a name a control plane handed a client to resolve and then send traffic to — a load
//! balancer's own DNS name, the per-Availability-Zone name beside it — is answered inside a VPC
//! with the addresses the service that OWNS the resource holds for that name, read off that
//! service's own records at the instant the query is carried; a name under a zone of that service
//! which it publishes NOTHING under is the name that does not exist its publisher says it is; and
//! a name no service of this emulator published anything under keeps whatever the readings below
//! it make of it. The answer is NOT authoritative: the authority for such a name is the publishing
//! service's zone and not this VPC's Resolver.
//!
//! The rows differ along what the rule generalises over: a published name standing for the nodes
//! of several zones, one standing for a single zone's node, the family asked for, the spelling the
//! name is asked in, a name the publisher states does not exist, and a name under no zone of that
//! service at all.
//!
//! The names come from the register the owning service records itself in
//! (`service_common::published_resource_names`), which is where every resolver of this emulator
//! reads them: this suite records a publisher over that register rather than planting records in a
//! zone, so what is asserted is that this resolver ASKS the owning service.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use service_com_amazonaws_route53resolver_route53resolver::state::{
    Answer, Resolution, ResponseCode, StoredVpcDns, PROTOCOL_UDP, TYPE_A, TYPE_AAAA,
    VPC_RESOLVER_LINK_LOCAL_OCTETS,
};
use service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::harness::emulator_on;

/// The zone the publisher below owns, under which it publishes its resources' names.
const ZONE: &str = ".elb.us-east-1.localhost";

/// The name the publisher gives one resource of its own, which stands for every node it has.
const RESOURCE_NAME: &str = "probe-nlb-0123456789abcdef.elb.us-east-1.localhost";

/// The name it gives ONE Availability Zone of that resource, which stands for the node there.
const ZONAL_NAME: &str = "use1-az1.probe-nlb-0123456789abcdef.elb.us-east-1.localhost";

/// A name under the publisher's own zone it publishes NOTHING under — the zonal name of a zone the
/// resource has no node in.
const ABSENT_NAME: &str = "use1-az4.probe-nlb-0123456789abcdef.elb.us-east-1.localhost";

/// A name under no zone of that service at all.
const ELSEWHERE_NAME: &str = "broker.nowhere-published.com";

/// The addresses the resource's nodes answer at, one per zone: addresses of the private space a
/// resource's nodes really sit in.
const NODE_ADDRESSES: [&str; 2] = ["10.21.1.90", "10.21.2.90"];

/// The TTL this plane answers a record of its own with, which a published name's record carries.
const ANSWER_TTL: i64 = 60;

/// The address the client asking these questions holds inside its VPC.
const SOURCE_IP: &str = "10.0.3.44";

/// One service's published resource names, as the service that owns the resource answers them.
struct PublishedResourceZone;

impl PublishedResourceNames for PublishedResourceZone {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
        // A name of no zone of this service's own is one it says nothing about.
        asked
            .strip_suffix(ZONE)
            .filter(|label| !label.is_empty())?;
        let addresses: Vec<IpAddr> = match asked.as_str() {
            RESOURCE_NAME => NODE_ADDRESSES
                .iter()
                .map(|address| address.parse().expect("a test address"))
                .collect(),
            ZONAL_NAME => vec![NODE_ADDRESSES[0].parse().expect("a test address")],
            _unpublished => Vec::new(),
        };
        if addresses.is_empty() {
            return Some(PublishedNameAnswer::Nonexistent(ZoneAuthority {
                zone: ZONE.trim_start_matches('.').to_string(),
                start_of_authority: format!(
                    "localhost. {}",
                    service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
                ),
                ttl: service_common::dns_record_wire::ZONE_SOA_TTL,
            }));
        }
        Some(PublishedNameAnswer::Addresses(addresses))
    }
}

/// One row: the question asked, and the answer the Resolver must come back with.
struct Row {
    case: &'static str,
    name: &'static str,
    record_type: &'static str,
    code: ResponseCode,
    /// The answer section, as `(owner name, record type, value)`.
    records: Vec<(String, &'static str, String)>,
}

/// A name as this emulator's DNS canonicalises one: terminated by the root dot, which is the form
/// every record of an answer carries.
fn fully_qualified(name: &str) -> String {
    format!("{name}.")
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the name the owning service published for the whole resource",
            name: RESOURCE_NAME,
            record_type: TYPE_A,
            code: ResponseCode::NoError,
            records: NODE_ADDRESSES
                .iter()
                .map(|address| {
                    (
                        fully_qualified(RESOURCE_NAME),
                        TYPE_A,
                        (*address).to_string(),
                    )
                })
                .collect(),
        },
        Row {
            case: "the same name spelled with the root and in capitals, which names the same \
                   resource",
            name: "PROBE-NLB-0123456789ABCDEF.ELB.US-EAST-1.LOCALHOST.",
            record_type: TYPE_A,
            code: ResponseCode::NoError,
            records: NODE_ADDRESSES
                .iter()
                .map(|address| {
                    (
                        fully_qualified(RESOURCE_NAME),
                        TYPE_A,
                        (*address).to_string(),
                    )
                })
                .collect(),
        },
        Row {
            case: "the name it published for one zone of that resource",
            name: ZONAL_NAME,
            record_type: TYPE_A,
            code: ResponseCode::NoError,
            records: vec![(
                fully_qualified(ZONAL_NAME),
                TYPE_A,
                NODE_ADDRESSES[0].to_string(),
            )],
        },
        Row {
            case: "a family the published name holds no address of",
            name: RESOURCE_NAME,
            record_type: TYPE_AAAA,
            code: ResponseCode::NoError,
            records: Vec::new(),
        },
        Row {
            case: "a name under the publisher's zone it publishes nothing under",
            name: ABSENT_NAME,
            record_type: TYPE_A,
            code: ResponseCode::NxDomain,
            records: Vec::new(),
        },
        Row {
            case: "a name under no zone of that service at all",
            name: ELSEWHERE_NAME,
            record_type: TYPE_A,
            code: ResponseCode::ServFail,
            records: Vec::new(),
        },
    ]
}

/// RULE: see the module doc — a published resource name resolves inside a VPC to the addresses its
/// own service holds for it, and a name that service publishes nothing under does not exist.
#[tokio::test]
async fn the_vpc_resolver_answers_a_name_a_service_published_for_its_own_resource() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = emulator_on(Arc::clone(&engine));
    let vpc = emulator.hold_vpc();
    PublishedResourceNameRegister::of(&*engine)
        .expect("the engine vends the register")
        .registering("elasticloadbalancing", Arc::new(PublishedResourceZone));

    let plane = StoredVpcDns::of(&*engine).expect("the engine carries this service's own store");
    let view = plane.view_for_client(&vpc, SOURCE_IP, &[]);
    let resolver = Ipv4Addr::from(VPC_RESOLVER_LINK_LOCAL_OCTETS).to_string();

    for row in rows() {
        let answer = match view.answer(&resolver, row.name, row.record_type, PROTOCOL_UDP) {
            Resolution::Answered(answer) => answer,
            other => panic!(
                "case {:?}: expected the VPC's resolver at {resolver} to answer {} {}, got \
                 {other:?}",
                row.case, row.name, row.record_type
            ),
        };
        assert_eq!(
            answer.code, row.code,
            "case {:?}: expected response code {:?}, got {:?} ({answer:?})",
            row.case, row.code, answer.code
        );
        assert!(
            !answer.authoritative,
            "case {:?}: the authority for a published name is its publisher's zone, got \
             {answer:?}",
            row.case
        );
        let answered = reported(&answer);
        let expected: Vec<(String, String, String)> = row
            .records
            .iter()
            .map(|(name, record_type, value)| {
                (name.clone(), (*record_type).to_string(), value.clone())
            })
            .collect();
        assert_eq!(
            answered, expected,
            "case {:?}: expected the answer section {expected:?}, got {answered:?}",
            row.case
        );
        for record in &answer.records {
            assert_eq!(
                record.ttl, ANSWER_TTL,
                "case {:?}: expected every record to carry the TTL this plane answers with, got \
                 {record:?}",
                row.case
            );
        }
    }
}

/// The answer section as a row states one.
fn reported(answer: &Answer) -> Vec<(String, String, String)> {
    answer
        .records
        .iter()
        .map(|record| {
            (
                record.name.clone(),
                record.record_type.clone(),
                record.value.clone(),
            )
        })
        .collect()
}
