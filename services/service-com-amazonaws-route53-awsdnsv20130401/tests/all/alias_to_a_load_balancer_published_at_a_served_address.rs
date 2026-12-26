// SPDX-License-Identifier: CC0-1.0

//! What an ALIAS record set is answered with when its target is BOTH a name another service
//! published for one of its own resources AND an address this emulator serves a data plane at —
//! which is exactly what a load balancer of this emulator publishes as its `DNSName`.
//!
//! RULE: **an `AliasTarget` names "the Amazon Web Services resource … that you want to route
//! traffic to", and `RecordDataEntry` documents the answer for an alias to such a resource as "an
//! IP address … for the … resource" — so where the owning service publishes that name, the query
//! is answered with the addresses THAT service reports the resource's nodes hold, in the family
//! the question asked about, and never with an address of the emulator serving the alias. A
//! target whose name no service published is unaffected: it is still answered as the endpoint it
//! names.** With `EvaluateTargetHealth` false the addresses are answered whatever condition the
//! resource is in — "when `EvaluateTargetHealth` is `true`, an alias resource record set inherits
//! the health of the referenced Amazon Web Services resource, such as an ELB load balancer"
//! (`AliasTarget$EvaluateTargetHealth`), so only the evaluating sibling reads that condition.
//!
//! Why this shape in particular: a load balancer of this emulator is published at BOTH registers
//! at once. Its `DNSName` is announced as an address a client may dial
//! (`service_common::published_data_planes`) and the same value is published as a NAME standing
//! for the load balancer's nodes (`service_common::published_resource_names`), and the host of
//! that value sits in the zone reserved for the interface the core binds its listeners on — so
//! reading the SERVED address of the endpoint, rather than the resource's own published
//! addresses, answers the loopback interface for every load balancer alike. The resource's own
//! service is the only thing that knows where its nodes are, so its answer is the one that
//! decides.
//!
//! Both registers are another service's to write, so this suite registers them itself — a
//! publisher of three resources, each with the two published values a load balancer carries (the
//! `host:port` the control plane handed out and the bare name beside it) and the node addresses
//! its own service reports — and then drives the answers through this service's HTTP surface and
//! off the wire of the zone's own delegated name servers, which is where a client reads them.
//!
//! The rows span what the rule generalises over: how many nodes the resource holds (one, two),
//! which families their addresses are in (IPv4 only, IPv4 and IPv6 together) against the family
//! the query asks about, which of the two published values the target names, the spelling of the
//! target (as published, fully qualified, upper case), and a target this emulator serves a plane
//! at that no service published a name for.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier, DNS_PORT};
use service_common::published_data_planes::PublishedPlanes;
use service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames,
};
use simple_dns::rdata::RData;
use simple_dns::{Name, Packet, PacketFlag, Question, QCLASS, QTYPE, RCODE, TYPE};
use smithy_server_runtime::MultiServiceRouter;

use crate::dns_answers::{ask_for, record_data, response_code};
use crate::hosted_zone_records::{call, create_zone_body, Reply};
use crate::record_set_validation::{change, submit, Rrset};

/// The zone every row below is queried inside.
const ZONE: &str = "balancer-alias.example.com";

/// The hosted zone id the rows name in their `AliasTarget`: the one Elastic Load Balancing hands a
/// caller for its own load balancers in the Region the targets below were minted over
/// (`CanonicalHostedZoneNameID`; `service_common::elb_hosted_zones` holds the published table),
/// which is no zone of this account — so what the rows turn on is the target itself rather than
/// the zone it was declared under.
const FOREIGN_ZONE_ID: &str = "Z1H1FL5HABSF5";

/// The response code of a query the zone answers, record data or not.
const NOERROR: &str = "NOERROR";

/// The id of every query this suite frames, one exchange at a time.
const QUERY_ID: u16 = 0x6c21;

/// The signing name the service that opened each listener below records itself under, which is
/// what a reader of a published address reads back as the service answering there.
const BALANCING: &str = "elasticloadbalancing";

/// ONE resource its own service publishes: the two values a load balancer's control plane hands a
/// client — the `host:port` it published as the resource's `DNSName` and the bare name beside it —
/// and the addresses its nodes hold, which is what its service answers a query for either value
/// with.
struct Published {
    /// The value published as the resource's `DNSName`: the minted name ahead of the port of the
    /// socket this emulator serves it at, which is also announced as an address a client dials.
    value: &'static str,
    /// The NAME kept beside that value, carrying no port.
    name: &'static str,
    /// The addresses of the resource's own nodes, one per subnet it is attached to, IPv4 first as
    /// a resolver that prefers it answers.
    addresses: &'static [&'static str],
}

/// An internal load balancer with a node in each of two subnets: its nodes carry the private
/// addresses of those subnets.
const TWO_NODES: Published = Published {
    value: "internal-probe-nodes-9f1c2d.us-west-2.elb.localhost:41751",
    name: "internal-probe-nodes-9f1c2d.us-west-2.elb.localhost",
    addresses: &["10.42.1.19", "10.42.2.37"],
};

/// One attached to a single subnet, so it has one node.
const ONE_NODE: Published = Published {
    value: "internal-probe-single-3b7a44.us-west-2.elb.localhost:41752",
    name: "internal-probe-single-3b7a44.us-west-2.elb.localhost",
    addresses: &["10.42.3.5"],
};

/// One reached in both address families, whose single node holds an address of each.
const DUAL_STACK: Published = Published {
    value: "probe-dualstack-5c8e01.us-west-2.elb.localhost:41753",
    name: "probe-dualstack-5c8e01.us-west-2.elb.localhost",
    addresses: &["10.42.4.8", "2001:db8:42::8"],
};

/// Every resource the publisher below answers for.
const PUBLISHED: &[Published] = &[TWO_NODES, ONE_NODE, DUAL_STACK];

/// An address this emulator SERVES a plane at that no service published a NAME for: the register
/// of published names decides nothing about it, so it is answered as the endpoint it names — the
/// branch the rule leaves exactly as it was.
const PLANE_ONLY: &str = "probe-unpublished-7d2f90.us-west-2.elb.localhost:41754";

/// The address a name under the zone reserved for the interface the core binds its listeners on
/// resolves to, which is what [`PLANE_ONLY`] is answered with.
const SERVED_ADDRESS: &str = "127.0.0.1";

/// The resources' own service, as the service that owns them answers for them: a published value
/// or the name beside it stands for that resource's node addresses, and whether anything behind it
/// is SERVING is a condition the owner can move — which is what makes the health an alias inherits
/// a reading of the live record rather than of a copy.
struct BalancerNodes {
    /// Whether the resources this publisher owns are serving right now.
    serving: Arc<AtomicBool>,
}

impl PublishedResourceNames for BalancerNodes {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let published = resource(name)?;
        Some(PublishedNameAnswer::Addresses(
            published
                .addresses
                .iter()
                .map(|address| address.parse::<IpAddr>().expect("a published address"))
                .collect(),
        ))
    }

    fn published_name_health(&self, name: &str) -> Option<bool> {
        resource(name).map(|_published| self.serving.load(Ordering::SeqCst))
    }
}

/// The resource `name` names, by either of the two values its control plane published for it, or
/// `None` for a name this publisher owns nothing under.
///
/// A name is compared without its trailing dot and without regard to case (RFC 4343), exactly as
/// the owning service's own register compares one.
fn resource(name: &str) -> Option<&'static Published> {
    let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
    PUBLISHED
        .iter()
        .find(|published| published.value == asked || published.name == asked)
}

/// A router with just this service mounted, beside the registers the services that own resources
/// record them in: the addresses this emulator serves planes at, and the names their owners
/// publish for their own resources. Answers the handle on the serving condition as well, which is
/// the owner's to move.
fn mounted(serving: bool) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, Arc<AtomicBool>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    // What a load balancer of this emulator announces when its socket is opened: the value it
    // published as its `DNSName` is an address a client may dial, and the service answering there
    // is Elastic Load Balancing's own.
    let planes = PublishedPlanes::of(&*engine).expect("the engine vends the records");
    for published in PUBLISHED {
        planes.publish(published.value, BALANCING);
    }
    planes.publish(PLANE_ONLY, BALANCING);
    let serving = Arc::new(AtomicBool::new(serving));
    PublishedResourceNameRegister::of(&*engine)
        .expect("the engine vends the register")
        .registering(
            BALANCING,
            Arc::new(BalancerNodes {
                serving: Arc::clone(&serving),
            }),
        );
    (router, engine, serving)
}

/// The register the service recorded its authoritative DNS in when it was mounted.
fn name_servers(engine: &Arc<engine::InMemoryEngine>) -> AuthoritativeDnsPlane {
    AuthoritativeDnsPlane::of(&**engine).expect("the engine vends the register")
}

/// Create [`ZONE`] and answer its bare id beside the hosts it was delegated to.
async fn create_zone(router: &MultiServiceRouter, reference: &str) -> (String, Vec<String>) {
    let reply: Reply = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, reference, ""),
    )
    .await;
    assert_eq!(
        reply.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        reply.status, reply.body
    );
    let id = reply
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
    (id, hosts)
}

/// Seed one record set and assert the batch was accepted.
async fn seed(router: &MultiServiceRouter, zone_id: &str, record: &Rrset) {
    let reply = submit(router, zone_id, &change("CREATE", record)).await;
    assert_eq!(
        reply.status, 200,
        "seeding {record:?}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
}

/// Seed one alias record set that EVALUATES its target's health, which is the member the builder
/// above writes as false.
async fn seed_evaluating(router: &MultiServiceRouter, zone_id: &str, record: &Rrset) {
    let evaluating = change("CREATE", record).replace(
        "<EvaluateTargetHealth>false</EvaluateTargetHealth>",
        "<EvaluateTargetHealth>true</EvaluateTargetHealth>",
    );
    let reply = submit(router, zone_id, &evaluating).await;
    assert_eq!(
        reply.status, 200,
        "seeding {record:?}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
}

/// One question, as a client frames it on the wire.
fn query(name: &str, kind: QTYPE) -> Vec<u8> {
    let mut packet = Packet::new_query(QUERY_ID);
    packet.questions.push(Question::new(
        Name::new(name).expect("a test name"),
        kind,
        QCLASS::CLASS(simple_dns::CLASS::IN),
        false,
    ));
    packet.build_bytes_vec().expect("the query encodes")
}

/// What one exchange with a name server came to: the response code, whether the server claimed
/// authority, and each answer record as `(owner name, type code, value)`.
#[derive(Debug)]
struct Answered {
    code: RCODE,
    authoritative: bool,
    records: Vec<(String, u16, String)>,
}

impl Answered {
    /// The record data of the answer, in the order the server wrote it.
    fn values(&self) -> Vec<String> {
        self.records
            .iter()
            .map(|(_name, _type_code, value)| value.clone())
            .collect()
    }
}

/// Ask the name server published under `host` about `name` of `kind`, exactly as a client
/// following the zone's delegation does: resolve the published host, then exchange one DNS message
/// with the server at the address it resolves to.
fn asked_wire(
    plane: &AuthoritativeDnsPlane,
    case: &str,
    host: &str,
    name: &str,
    kind: QTYPE,
) -> Answered {
    let addresses = plane.name_server_addresses(host);
    assert!(
        !addresses.is_empty(),
        "case {case:?}: the published name server {host:?} must resolve to an address, got \
         {addresses:?}"
    );
    let address = addresses[0];
    let reply = plane
        .reply(address, DNS_PORT, &query(name, kind), &Querier::nowhere())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the server at {address} must answer the query for {name:?}")
        });
    let parsed = Packet::parse(&reply)
        .unwrap_or_else(|error| panic!("case {case:?}: the reply must parse: {error}"));
    Answered {
        code: parsed.rcode(),
        authoritative: parsed.has_flags(PacketFlag::AUTHORITATIVE_ANSWER),
        records: parsed
            .answers
            .iter()
            .map(|record| {
                (
                    record.name.to_string().trim_end_matches('.').to_string(),
                    u16::from(record.rdata.type_code()),
                    rendered(&record.rdata),
                )
            })
            .collect(),
    }
}

/// One answer record's data in the presentation form a record set holds it in, read back off the
/// wire: the inverse of what the server wrote, so what is asserted is the bytes it answered with
/// rather than the value it was given.
fn rendered(rdata: &RData<'_>) -> String {
    match rdata {
        RData::A(address) => std::net::Ipv4Addr::from(address.address).to_string(),
        RData::AAAA(address) => std::net::Ipv6Addr::from(address.address).to_string(),
        RData::CNAME(name) => name.0.to_string(),
        other => format!("{other:?}"),
    }
}

/// The record type `keyword` names, as a question asks about it, beside the type code that
/// question's answers carry (RFC 1035 §3.2.2 for `A`, RFC 3596 §2.1 for `AAAA`).
fn asked_type(keyword: &str) -> (QTYPE, u16) {
    match keyword {
        "A" => (QTYPE::TYPE(TYPE::A), 1),
        "AAAA" => (QTYPE::TYPE(TYPE::AAAA), 28),
        other => panic!("the suite asks no questions of type {other:?}"),
    }
}

/// The zone under test and the two surfaces a client reads an answer out of it from: the checking
/// tool the API offers, and the wire of each name server the zone was delegated to.
struct Answers<'a> {
    router: &'a MultiServiceRouter,
    plane: &'a AuthoritativeDnsPlane,
    zone_id: String,
    hosts: Vec<String>,
}

impl Answers<'_> {
    /// Assert one name is answered with `expected` on BOTH of them, which is what makes the answer
    /// a client reads the same answer the API reports.
    async fn assert_answered(&self, case: &str, name: &str, rr_type: &str, expected: &[&str]) {
        let reply = ask_for(self.router, &self.zone_id, name, rr_type).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from TestDNSAnswer, got {} with body {}",
            reply.status, reply.body
        );
        let code = response_code(&reply);
        assert_eq!(
            code, NOERROR,
            "case {case:?}: expected {NOERROR}, got {code:?} with body {}",
            reply.body
        );
        let answered = record_data(&reply);
        assert_eq!(
            answered, expected,
            "case {case:?}: expected the record data {expected:?}, got {answered:?}"
        );

        let (kind, type_code) = asked_type(rr_type);
        for host in &self.hosts {
            let case = format!("{case} asked of {host}");
            let served = asked_wire(self.plane, &case, host, name, kind);
            assert_eq!(
                served.code,
                RCODE::NoError,
                "case {case:?}: expected NOERROR, got {served:?}"
            );
            assert!(
                served.authoritative,
                "case {case:?}: the zone's own name server answers with authority, got {served:?}"
            );
            let values = served.values();
            assert_eq!(
                values,
                expected
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected {expected:?} on the wire, got {served:?}"
            );
            for (owner, answered_type, _value) in &served.records {
                assert!(
                    owner.eq_ignore_ascii_case(name),
                    "case {case:?}: the record is answered under the aliased name, got {served:?}"
                );
                assert_eq!(
                    *answered_type, type_code,
                    "case {case:?}: the record carries the type asked about, got {served:?}"
                );
            }
        }
    }
}

/// One row: the alias record set to seed, the query to ask of it, and the record data the answer
/// must carry.
struct Row {
    case: &'static str,
    /// The name the alias record set stands at, inside [`ZONE`].
    name: &'static str,
    /// The record set's own type, which is also the type queried.
    rr_type: &'static str,
    /// The `AliasTarget.DNSName` the record set routes to.
    target: &'static str,
    /// The record data the query must be answered with.
    answer: &'static [&'static str],
}

/// The rows, crossing how many nodes a published resource holds and in which families with the
/// family the query asks about, over both published values and every spelling of them.
const ROWS: &[Row] = &[
    Row {
        case: "an A query for the value a two-node load balancer published as its DNSName",
        name: "two-nodes.balancer-alias.example.com",
        rr_type: "A",
        target: TWO_NODES.value,
        answer: TWO_NODES.addresses,
    },
    Row {
        case: "the same load balancer named by the bare name beside that value",
        name: "two-nodes-named.balancer-alias.example.com",
        rr_type: "A",
        target: TWO_NODES.name,
        answer: TWO_NODES.addresses,
    },
    Row {
        case: "an AAAA query for that IPv4-only load balancer: the name exists, the type does not",
        name: "two-nodes.balancer-alias.example.com",
        rr_type: "AAAA",
        target: TWO_NODES.value,
        answer: &[],
    },
    Row {
        case: "an A query for a load balancer with a single node",
        name: "one-node.balancer-alias.example.com",
        rr_type: "A",
        target: ONE_NODE.value,
        answer: ONE_NODE.addresses,
    },
    Row {
        case: "an A query for a load balancer reached in both families",
        name: "dual.balancer-alias.example.com",
        rr_type: "A",
        target: DUAL_STACK.value,
        answer: &["10.42.4.8"],
    },
    Row {
        case: "an AAAA query for that same load balancer",
        name: "dual.balancer-alias.example.com",
        rr_type: "AAAA",
        target: DUAL_STACK.value,
        answer: &["2001:db8:42::8"],
    },
    Row {
        case: "a target written fully qualified",
        name: "dotted.balancer-alias.example.com",
        rr_type: "A",
        target: "internal-probe-nodes-9f1c2d.us-west-2.elb.localhost:41751.",
        answer: TWO_NODES.addresses,
    },
    Row {
        case: "a target written in upper case",
        name: "shouted.balancer-alias.example.com",
        rr_type: "A",
        target: "INTERNAL-PROBE-SINGLE-3B7A44.US-WEST-2.ELB.LOCALHOST:41752",
        answer: ONE_NODE.addresses,
    },
    Row {
        case: "a target this emulator serves a plane at that no service published a name for",
        name: "unpublished.balancer-alias.example.com",
        rr_type: "A",
        target: PLANE_ONLY,
        answer: &[SERVED_ADDRESS],
    },
];

#[tokio::test]
async fn an_alias_answers_the_node_addresses_its_targets_own_service_publishes() {
    let (router, engine, _serving) = mounted(true);
    let (zone_id, hosts) = create_zone(&router, "balancer-alias-nodes").await;
    let plane = name_servers(&engine);
    let answers = Answers {
        router: &router,
        plane: &plane,
        zone_id: zone_id.clone(),
        hosts,
    };

    let mut seeded: Vec<(&str, &str)> = Vec::new();
    for row in ROWS {
        if seeded.contains(&(row.name, row.rr_type)) {
            continue;
        }
        seeded.push((row.name, row.rr_type));
        seed(
            &router,
            &zone_id,
            &Rrset::new(row.name, row.rr_type).alias(FOREIGN_ZONE_ID, row.target),
        )
        .await;
    }

    for row in ROWS {
        answers
            .assert_answered(row.case, row.name, row.rr_type, row.answer)
            .await;
        // The defect this pins: the published value's own host sits in the zone reserved for the
        // interface the core binds its listeners on, so reading the endpoint's SERVED address
        // answers that interface for every load balancer alike. A resource whose own service
        // publishes its nodes is answered THEIR addresses instead.
        if resource(row.target).is_some() {
            for address in row.answer {
                assert_ne!(
                    *address, SERVED_ADDRESS,
                    "case {:?}: expected a node address of the resource rather than the address \
                     this emulator serves the alias at",
                    row.case
                );
            }
        }
    }
}

/// The address the SECONDARY of the failover pair below answers with, which is a record set of the
/// zone's own rather than a resource of another service.
const STANDBY: &str = "192.0.2.44";

#[tokio::test]
async fn a_non_evaluating_alias_answers_its_target_whatever_condition_it_is_in() {
    // The health half of the rule: with `EvaluateTargetHealth` false the alias answers the
    // resource's node addresses whatever its own service reports about it, and only the
    // evaluating sibling beside it inherits that condition.
    let (router, engine, serving) = mounted(false);
    let (zone_id, hosts) = create_zone(&router, "balancer-alias-health").await;
    let plane = name_servers(&engine);
    let answers = Answers {
        router: &router,
        plane: &plane,
        zone_id: zone_id.clone(),
        hosts,
    };
    let ignored = format!("ignored.{ZONE}");
    let failover = format!("failover.{ZONE}");
    seed(
        &router,
        &zone_id,
        &Rrset::new(&ignored, "A").alias(FOREIGN_ZONE_ID, TWO_NODES.value),
    )
    .await;
    // The failover pair: a PRIMARY alias evaluating its target beside a SECONDARY of the zone's
    // own, which is what the non-evaluating record above has to be told apart from.
    seed_evaluating(
        &router,
        &zone_id,
        &Rrset::new(&failover, "A")
            .set_identifier("primary")
            .routing("<Failover>PRIMARY</Failover>")
            .alias(FOREIGN_ZONE_ID, TWO_NODES.value),
    )
    .await;
    seed(
        &router,
        &zone_id,
        &Rrset::new(&failover, "A")
            .set_identifier("secondary")
            .routing("<Failover>SECONDARY</Failover>")
            .ttl(60)
            .values(&[STANDBY]),
    )
    .await;

    // (case, what the resource's own service reports, what the evaluating name answers)
    let rows: &[(&str, bool, &[&str])] = &[
        (
            "while nothing behind the load balancer is in service",
            false,
            &[STANDBY],
        ),
        ("once it is serving", true, TWO_NODES.addresses),
        (
            "and again once it stops",
            false,
            &[STANDBY],
        ),
    ];
    for (case, reports_serving, expected) in rows {
        serving.store(*reports_serving, Ordering::SeqCst);
        answers
            .assert_answered(
                &format!("the evaluating alias {case}"),
                &failover,
                "A",
                expected,
            )
            .await;
        answers
            .assert_answered(
                &format!("the alias that evaluates nothing {case}"),
                &ignored,
                "A",
                TWO_NODES.addresses,
            )
            .await;
    }
}
