// SPDX-License-Identifier: CC0-1.0

//! What the hosted zone of a Cloud Map PUBLIC DNS namespace ANSWERS a query with.
//!
//! RULE under test: the name of a Cloud Map service is answered with the record of EVERY
//! instance registered right then, because Cloud Map publishes one record set per instance
//! under `<service>.<namespace>` as the members of one routing group, and "Route 53 returns
//! the applicable value for up to eight instances" for the MULTIVALUE policy
//! (`DnsConfig$RoutingPolicy`) — while a WEIGHTED group answers with one member. A name of
//! the namespace no instance registers is a name the zone does not hold.
//!
//! A public DNS namespace IS a Route 53 public hosted zone ("`HostedZoneId` — The ID for the
//! Route 53 hosted zone that Cloud Map creates when you create a namespace",
//! `DnsProperties$HostedZoneId`), delegated to the four name servers its delegation set
//! publishes (`DelegationSet$NameServers`) — so the zone Cloud Map reports is read here
//! through Route 53's own operations, which is what a client following that delegation
//! reaches.
//!
//! The rows differ along what the rule generalises over: the routing policy of the group (the
//! default and `WEIGHTED`), how many instances are registered (one, two, three) and the TTL
//! the service declares.
//!
//! The sibling suite `route53_zone_records` reads the record SETS the same registrations
//! publish; this one reads what a simulated QUERY of the zone is answered with. Both drive
//! Cloud Map through `MultiServiceRouter::dispatch` and read Route 53 back through its own
//! API, over the one harness in `tests/all/cloud_map_core.rs` and the one Route 53 client in
//! `tests/all/route53_zone_records.rs`. What STATUS the operations each write files reach, and
//! when, is the rule `tests/all/async_namespace_operations.rs` reads; this suite reads only what
//! the zone answers once they have been written.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::cloud_map_core::{emulator, ok};
use super::route53_zone_records::{namespace_with_zone, route53};

/// The public DNS namespace every service below lives in. A name under the second-level
/// domain RFC 2606 §3 reserves for documentation, so no row names anything the public DNS
/// delegates.
const NAMESPACE: &str = "cloudmappublic.example.com";

/// The response codes a zone answers a simulated query with (`DNSRCode`).
const NOERROR: &str = "NOERROR";
/// See [`NOERROR`].
const NXDOMAIN: &str = "NXDOMAIN";

/// How many name servers a hosted zone's delegation set publishes: "a delegation set, which
/// is a group of four Route 53 name servers" (`DelegationSet$NameServers`).
const DELEGATION_SET_SIZE: usize = 4;

/// The instance attribute an `A` record's value is read from (`RegisterInstance$Attributes`).
const ATTRIBUTE_IPV4: &str = "AWS_INSTANCE_IPV4";

/// What a simulated query of the zone `zone_id` for `name` of `record_type` was answered
/// with: the response code, and the record data entries of the answer — "information similar
/// to what you would expect from the answer section of the dig command" (`TestDNSAnswer`),
/// which is the same reading the zone's own name servers answer a query over the wire with.
async fn answered(
    router: &MultiServiceRouter,
    zone_id: &str,
    name: &str,
    record_type: &str,
    case: &str,
) -> (String, Vec<String>) {
    let answer = route53(router)
        .test_dns_answer()
        .hosted_zone_id(zone_id)
        .record_name(name)
        .record_type(::aws_sdk_route53::types::RrType::from(record_type))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the zone {zone_id} must answer for {name}: {error}")
        });
    let mut data: Vec<String> = answer.record_data().iter().map(String::clone).collect();
    data.sort();
    (answer.response_code().to_string(), data)
}

/// One row: the Cloud Map service a case creates, the instances it registers and how many of
/// their records ONE answer carries.
struct Row {
    case: &'static str,
    service: &'static str,
    /// The `RoutingPolicy` the `DnsConfig` names, or `None` to leave the member out (the
    /// default, `MULTIVALUE`).
    routing_policy: Option<&'static str>,
    ttl: i64,
    /// The addresses registered, one instance each.
    addresses: &'static [&'static str],
    /// How many of them ONE answer carries: every one for a multivalue group, one for a
    /// weighted group.
    answers_per_query: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "two instances on the default routing policy",
        service: "web",
        routing_policy: None,
        ttl: 60,
        addresses: &["192.0.2.11", "192.0.2.12"],
        answers_per_query: 2,
    },
    Row {
        case: "three instances on MULTIVALUE named explicitly",
        service: "api",
        routing_policy: Some("MULTIVALUE"),
        ttl: 15,
        addresses: &["192.0.2.21", "192.0.2.22", "192.0.2.23"],
        answers_per_query: 3,
    },
    Row {
        case: "two instances on WEIGHTED, which answers with one of them",
        service: "weighted",
        routing_policy: Some("WEIGHTED"),
        ttl: 30,
        addresses: &["192.0.2.31", "192.0.2.32"],
        answers_per_query: 1,
    },
    Row {
        case: "a single instance",
        service: "solo",
        routing_policy: None,
        ttl: 10,
        addresses: &["192.0.2.41"],
        answers_per_query: 1,
    },
];

#[tokio::test]
async fn a_public_namespaces_zone_answers_every_registered_instance_of_its_services() {
    let router = emulator();
    let (namespace, zone_id) = namespace_with_zone(
        &router,
        "CreatePublicDnsNamespace",
        json!({ "Name": NAMESPACE, "CreatorRequestId": "cloud-map-public-zone" }),
    )
    .await;

    // The namespace's zone is a zone Route 53 HOLDS, delegated to the four name servers its
    // delegation set publishes — which is what a client following the delegation resolves.
    let read_zone = route53(&router)
        .get_hosted_zone()
        .id(&zone_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the namespace's own zone must be readable: {error}"));
    let zone_name = read_zone
        .hosted_zone()
        .map(|zone| zone.name().to_string())
        .unwrap_or_default();
    assert_eq!(
        zone_name,
        format!("{NAMESPACE}."),
        "expected the zone to carry the namespace's name, got {zone_name:?}"
    );
    let name_servers: Vec<String> = read_zone
        .delegation_set()
        .map(|set| set.name_servers().to_vec())
        .unwrap_or_default();
    assert_eq!(
        name_servers.len(),
        DELEGATION_SET_SIZE,
        "expected {DELEGATION_SET_SIZE} name servers in the delegation set, got \
         {name_servers:?}"
    );
    let mut distinct = name_servers.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        name_servers.len(),
        "expected four name servers a client can tell apart, got {name_servers:?}"
    );

    for row in ROWS {
        let case = row.case;
        let mut dns_config = json!({ "DnsRecords": [{ "Type": "A", "TTL": row.ttl }] });
        if let Some(policy) = row.routing_policy {
            dns_config["RoutingPolicy"] = json!(policy);
        }
        let created = ok(
            &router,
            "CreateService",
            json!({
                "Name": row.service,
                "NamespaceId": namespace.clone(),
                "DnsConfig": dns_config,
            }),
        )
        .await;
        let service_id = created["Service"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the service's Id, got {created}"))
            .to_string();
        let name = format!("{}.{NAMESPACE}", row.service);

        // Nothing is registered yet, so the zone holds no name there at all.
        let (code, records) = answered(&router, &zone_id, &name, "A", case).await;
        assert_eq!(
            (code.as_str(), records.as_slice()),
            (NXDOMAIN, [].as_slice()),
            "case {case:?}: with no instance registered, {name} must be a name the zone does \
             not hold"
        );

        for (index, address) in row.addresses.iter().enumerate() {
            register(&router, &service_id, &format!("{}-{index}", row.service), address).await;
        }

        let (code, records) = answered(&router, &zone_id, &name, "A", case).await;
        assert_eq!(
            code, NOERROR,
            "case {case:?}: expected {name} to be answered {NOERROR}, got {records:?}"
        );
        assert_eq!(
            records.len(),
            row.answers_per_query,
            "case {case:?}: expected {} record(s) for {name}, got {records:?}",
            row.answers_per_query
        );
        for record in &records {
            assert!(
                row.addresses.contains(&record.as_str()),
                "case {case:?}: expected a registered address among {:?} for {name}, got \
                 {record:?}",
                row.addresses
            );
        }
        if row.answers_per_query == row.addresses.len() {
            let mut expected: Vec<String> =
                row.addresses.iter().map(|value| (*value).to_string()).collect();
            expected.sort();
            assert_eq!(
                records, expected,
                "case {case:?}: expected {name} to be answered with every registered \
                 instance's address, got {records:?}"
            );
        }

        // A name of the namespace no service of it registers is a name the zone does not
        // hold, whatever its siblings publish.
        let unregistered = format!("absent-{}.{NAMESPACE}", row.service);
        let (code, records) = answered(&router, &zone_id, &unregistered, "A", case).await;
        assert_eq!(
            (code.as_str(), records.as_slice()),
            (NXDOMAIN, [].as_slice()),
            "case {case:?}: expected {unregistered} to be a name the zone does not hold"
        );

        // Deregistering an instance takes its record out of the answer, and deregistering
        // every instance takes the name out of the zone.
        deregister(&router, &service_id, &format!("{}-0", row.service)).await;
        let (code, records) = answered(&router, &zone_id, &name, "A", case).await;
        if row.addresses.len() == 1 {
            assert_eq!(
                (code.as_str(), records.as_slice()),
                (NXDOMAIN, [].as_slice()),
                "case {case:?}: with its only instance deregistered, {name} must be a name \
                 the zone does not hold"
            );
            continue;
        }
        assert_eq!(
            code, NOERROR,
            "case {case:?}: expected {name} to still be answered {NOERROR}, got {records:?}"
        );
        assert!(
            !records.contains(&row.addresses[0].to_string()),
            "case {case:?}: expected the deregistered instance's address to be gone from \
             {name}, got {records:?}"
        );
        for record in &records {
            assert!(
                row.addresses[1..].contains(&record.as_str()),
                "case {case:?}: expected an address still registered for {name}, got \
                 {record:?}"
            );
        }

        for index in 1..row.addresses.len() {
            deregister(&router, &service_id, &format!("{}-{index}", row.service)).await;
        }
        let (code, records) = answered(&router, &zone_id, &name, "A", case).await;
        assert_eq!(
            (code.as_str(), records.as_slice()),
            (NXDOMAIN, [].as_slice()),
            "case {case:?}: with every instance deregistered, {name} must be a name the zone \
             does not hold"
        );
    }
}

/// Register one instance of `service_id` carrying `address` as its IPv4 attribute.
async fn register(
    router: &MultiServiceRouter,
    service_id: &str,
    instance_id: &str,
    address: &str,
) {
    ok(
        router,
        "RegisterInstance",
        json!({
            "ServiceId": service_id,
            "InstanceId": instance_id,
            "Attributes": { ATTRIBUTE_IPV4: address },
        }),
    )
    .await;
}

/// Deregister one instance of `service_id`.
async fn deregister(router: &MultiServiceRouter, service_id: &str, instance_id: &str) {
    let _: Value = ok(
        router,
        "DeregisterInstance",
        json!({ "ServiceId": service_id, "InstanceId": instance_id }),
    )
    .await;
}
