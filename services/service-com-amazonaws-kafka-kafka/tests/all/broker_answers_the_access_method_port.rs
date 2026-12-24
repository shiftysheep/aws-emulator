// SPDX-License-Identifier: CC0-1.0

//! The PORT a cluster's brokers answer, driven end to end over the same `MultiServiceRouter`
//! the emulator serves from (the shared harness in `tests/all/kafka_harness.rs`).
//!
//! RULE under test: an Apache Kafka PORT is a property of the ACCESS METHOD, and Amazon MSK
//! publishes one per method ("Port information for Amazon MSK": 9092 in the clear, 9094 over
//! TLS, 9096 for SASL/SCRAM, 9098 for SASL/IAM, and the public and multi-VPC siblings of each
//! scheme on their own). So a broker of a cluster answers its OWN name on the port of every
//! access method that cluster offers — which is the pair every client configuration, every
//! security-group rule and every hard-coded broker address written for a method carries — and
//! answers nothing at the port of a method the cluster does not offer.
//!
//! What this adds to the suites beside it: `bootstrap_broker_ports` pins the port a PUBLISHED
//! pair carries (the one the core assigned that method's socket) and `broker_endpoint_names`
//! pins that each node's own name is answered at that same port; neither asks whether a client
//! that dials a broker at the port Amazon MSK documents for its method reaches that broker, so
//! an in-VPC client carrying the documented pair reached nothing.
//!
//! The rows differ along what the rule generalises over: which access methods the cluster
//! offers (the plaintext and TLS pair, both SASL mechanisms, the public siblings, the multi-VPC
//! siblings), how many broker nodes share the method's port (one, two, three — so a node that
//! is NOT the one the method's socket answers as is covered too), and which encryption the
//! client-broker setting admits. Each row stands its own emulator up, so what answers a port is
//! that row's own cluster.
//!
//! The documented port is then DIALLED and a real Apache Kafka session is driven on it, so what
//! the suite asserts is the broker's own answer rather than the register's bookkeeping.

use std::collections::BTreeSet;

use ::kafka_protocol::messages::{ApiKey, ApiVersionsRequest, ApiVersionsResponse};
use ::kafka_protocol::protocol::StrBytes;
use ::service_common::dialable_data_planes::DialablePlanes;

use crate::bootstrap_broker_cardinality::{published, split};
use crate::bootstrap_broker_ports::{method_of, METHOD_OF_MEMBER};
use crate::broker_endpoint_names::listed_nodes;
use crate::broker_plane_in_process_dial::Session;
use crate::kafka_harness::{ClusterRequest, Emulator};

/// The port Amazon MSK answers each access method's Apache Kafka connections on, from "Port
/// information for Amazon MSK" in the Amazon MSK Developer Guide — the catalog this service's
/// own `state::PORT_*` constants state, keyed by the method names
/// [`crate::bootstrap_broker_ports::METHOD_OF_MEMBER`] maps each published member to.
const DOCUMENTED_PORT_OF_METHOD: &[(&str, u16)] = &[
    ("plaintext", 9092),
    ("tls", 9094),
    ("sasl-scram", 9096),
    ("sasl-iam", 9098),
    ("public-tls", 9194),
    ("public-sasl-scram", 9196),
    ("public-sasl-iam", 9198),
    ("vpc-tls", 14094),
    ("vpc-sasl-scram", 14096),
    ("vpc-sasl-iam", 14098),
];

/// The documented port of the access method `method`, or a failure naming a method this
/// catalog does not know — which is a method the suite would otherwise skip silently.
fn documented_port(method: &str, case: &str) -> u16 {
    DOCUMENTED_PORT_OF_METHOD
        .iter()
        .find(|(known, _)| *known == method)
        .map(|(_, port)| *port)
        .unwrap_or_else(|| panic!("case {case:?}: {method} names no documented Amazon MSK port"))
}

/// One row: the cluster to stand up, how many broker nodes it holds, and one member it is
/// known to publish, which is what the wait below looks for.
struct Row {
    case: &'static str,
    brokers: i64,
    created: ClusterRequest,
    awaited: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The two unauthenticated schemes of one cluster: the ports in the clear and over
            // TLS are the methods' own, so one cluster answers both.
            case: "two brokers, unauthenticated in the clear and over TLS",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("method-port-two-unauthenticated")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // `NumberOfBrokerNodes` is `__integerMin1Max15`, so one node is the published
            // minimum — and that node is the one the method's socket answers as.
            case: "one broker, plaintext only",
            brokers: 1,
            created: ClusterRequest {
                client_broker: Some("PLAINTEXT"),
                brokers: 1,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("method-port-one-plaintext")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // Both SASL mechanisms, whose ports differ from each other and from the TLS one.
            case: "two brokers on both SASL mechanisms",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                sasl_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("method-port-two-sasl")
            },
            awaited: "bootstrapBrokerStringSaslIam",
        },
        Row {
            // The public siblings of a scheme are methods of their own, on ports of their own,
            // and three nodes mean two that the method's socket does not answer as.
            case: "three brokers published publicly over TLS and SASL/IAM",
            brokers: 3,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                tls_auth: Some(true),
                sasl_iam: Some(true),
                public_access: Some("SERVICE_PROVIDED_EIPS"),
                brokers: 3,
                subnets: vec!["subnet-a", "subnet-b", "subnet-c"],
                ..ClusterRequest::named("method-port-three-public")
            },
            awaited: "bootstrapBrokerStringPublicSaslIam",
        },
        Row {
            // And the multi-VPC siblings, on theirs.
            case: "two brokers with multi-VPC TLS, SCRAM and IAM",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                vpc_tls: Some(true),
                vpc_scram: Some(true),
                vpc_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("method-port-two-multi-vpc")
            },
            awaited: "bootstrapBrokerStringVpcConnectivitySaslIam",
        },
    ]
}

/// RULE: every broker node of a cluster answers its own name on the port Amazon MSK documents
/// for each access method the cluster offers, beside the port its published pair carries — and
/// answers nothing at the documented port of a method the cluster does not offer.
#[tokio::test]
async fn every_broker_answers_its_own_name_on_its_access_methods_port() {
    let rows = rows();
    // One emulator per row, all of them created first: the move out of `CREATING` is a span
    // the CLOCK owes each cluster, so the rows serve their spans alongside each other rather
    // than one after another — and what answers a port in one row is that row's own cluster.
    let mut stood_up = Vec::new();
    for row in &rows {
        let emulator = Emulator::new();
        let cluster = emulator.create_ok(&row.created).await;
        stood_up.push((emulator, cluster));
    }

    for (row, (emulator, cluster)) in rows.iter().zip(&stood_up) {
        let case = row.case;
        // A cluster still provisioning publishes no endpoints, and that move is one the clock
        // owes it, so this LOOKS AGAIN until it publishes rather than waiting out a span.
        emulator
            .published_bootstrap(cluster, row.awaited, case)
            .await;
        let members = published(emulator, cluster, case).await;
        assert!(
            !members.is_empty(),
            "case {case:?}: a cluster with brokers must publish a bootstrap string"
        );
        let planes = DialablePlanes::of(&*emulator.engine)
            .expect("the engine vends the register of the planes it serves");
        let listed = listed_nodes(emulator, cluster, case).await;
        let names: Vec<String> = (1..=row.brokers)
            .map(|id| {
                listed
                    .get(&id)
                    .and_then(|endpoints| endpoints.first().cloned())
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: ListNodes reported no endpoint for broker {id}")
                    })
            })
            .collect();

        // The methods this cluster OFFERS: every one a published member names.
        let mut offered: BTreeSet<&'static str> = BTreeSet::new();
        for (member, pairs) in &members {
            let probe = format!("{case} / {member}");
            let method = method_of(member, &probe);
            offered.insert(method);
            let port = documented_port(method, &probe);
            let (_, published_port) = split(
                pairs
                    .first()
                    .unwrap_or_else(|| panic!("case {probe:?}: a member publishes a pair")),
                &probe,
            );
            for (index, name) in names.iter().enumerate() {
                let id = index + 1;
                // The node answers at the METHOD's documented port, under its own name.
                let dialed = planes.dialable(name, port).unwrap_or_else(|| {
                    panic!(
                        "case {probe:?}: broker {id} must answer its own name {name:?} on the \
                         {method} port {port}"
                    )
                });
                assert_eq!(
                    dialed.authority.to_ascii_lowercase(),
                    format!("{name}:{port}").to_ascii_lowercase(),
                    "case {probe:?}: expected broker {id} to be held under {name}:{port}, got {:?}",
                    dialed.authority
                );
                assert_eq!(
                    dialed.served_by, "kafka",
                    "case {probe:?}: expected {name}:{port} to be served by kafka, got {:?}",
                    dialed.served_by
                );
                // And the port its published pair carries keeps answering, so the documented
                // one is ADDED to the node's addresses rather than replacing them.
                assert!(
                    planes.dialable(name, published_port).is_some(),
                    "case {probe:?}: broker {id} must keep answering {name:?} on the port its \
                     published pair carries, {published_port}"
                );
            }
        }

        // And a method this cluster does NOT offer has no endpoint at all, so nothing answers
        // at its documented port either.
        for (_, method) in METHOD_OF_MEMBER {
            if offered.contains(method) {
                continue;
            }
            let probe = format!("{case} / the {method} method it does not offer");
            let port = documented_port(method, &probe);
            for (index, name) in names.iter().enumerate() {
                let dialed = planes.dialable(name, port);
                assert!(
                    dialed.is_none(),
                    "case {probe:?}: broker {} must answer nothing on the {method} port {port}, \
                     got {dialed:?}",
                    index + 1
                );
            }
        }
    }
}

/// RULE: what answers at the documented port is the cluster's own BROKER — a client that dials
/// a node's name there drives a real Apache Kafka session with that cluster's brokers, the same
/// one a client of the published pair is served by.
#[tokio::test]
async fn the_documented_port_is_answered_by_the_clusters_own_broker() {
    let case = "a two-broker cluster reached in the clear";
    let emulator = Emulator::new();
    let cluster = emulator
        .create_ok(&ClusterRequest {
            client_broker: Some("PLAINTEXT"),
            brokers: 2,
            subnets: vec!["subnet-a", "subnet-b"],
            ..ClusterRequest::named("method-port-session")
        })
        .await;
    emulator
        .published_bootstrap(&cluster, "bootstrapBrokerString", case)
        .await;
    let planes = DialablePlanes::of(&*emulator.engine)
        .expect("the engine vends the register of the planes it serves");
    let listed = listed_nodes(&emulator, &cluster, case).await;
    let port = documented_port("plaintext", case);
    for id in 1..=2_i64 {
        let name = listed
            .get(&id)
            .and_then(|endpoints| endpoints.first().cloned())
            .unwrap_or_else(|| panic!("case {case:?}: ListNodes reported no broker {id}"));
        let probe = format!("{case} / broker {id} at {name}:{port}");
        let mut session = Session::opened(&planes, &format!("{name}:{port}"), &probe).await;
        let negotiated: ApiVersionsResponse = session
            .call(
                &probe,
                ApiKey::ApiVersions,
                3,
                &ApiVersionsRequest::default()
                    .with_client_software_name(StrBytes::from_static_str("method-port-client"))
                    .with_client_software_version(StrBytes::from_static_str("1")),
            )
            .await;
        assert_eq!(
            negotiated.error_code, 0,
            "case {probe:?}: the documented port must answer ApiVersions, got error code {}",
            negotiated.error_code
        );
        assert!(
            !negotiated.api_keys.is_empty(),
            "case {probe:?}: expected the broker to report the APIs it serves"
        );
    }
}
