// SPDX-License-Identifier: CC0-1.0

//! The broker names an Amazon MSK cluster PUBLISHES are names the DNS of its client VPC
//! ANSWERS, with the addresses the brokers really hold on that network.
//!
//! RULE: a provisioned cluster names each of its brokers with a per-node DNS name — the node's
//! own `b-<index>` label on the one cluster DNS name every node shares, the name `ListNodes`
//! reports for it — and each of those nodes is
//! placed on the account's network as an elastic network interface in one of the cluster's client
//! subnets, which is Amazon EC2's resource and therefore created THERE. Inside that VPC the names
//! resolve off those interfaces: the cluster DNS name answers one `A` record per broker node, each
//! address inside a client subnet's own CIDR block; a node's own name answers exactly that node's
//! address; and a `b-<index>` the cluster does NOT have is answered `NXDOMAIN` (RCODE 3) with no
//! records at all, because the zone is the cluster's own and there is nothing to recurse for.
//!
//! What the cluster PUBLISHES as an address to dial is the other half, asserted here too: every
//! pair of a bootstrap string carries the interface the core bound that access method's socket
//! on, one pair per broker node and all on the ONE port the method is published at — because a
//! published pair goes to the reading client's OWN resolver, which answers the single label the
//! loopback zone reserves and not a node name composed under it. The per-node names are the
//! nodes' IDENTITIES, reported by `ListNodes` and answered by this VPC's DNS.
//!
//! This suite lives beside the router because every half of that rule belongs to a different
//! service on ONE shared engine, exactly as the production router mounts them: the VPC, the
//! subnets and the interfaces are Amazon EC2's, created by EC2's own operations and read back from
//! its own inventory; the cluster and its published names are Amazon MSK's; and the resolver that
//! answers a query asked INSIDE the VPC is the one a function attached to that VPC is served by
//! (`service_com_amazonaws_lambda_awsgirapiservice::state::execution::vpc_network`), which reads
//! the names out of the register their owner records them in
//! (`service_common::vpc_resource_names`).
//!
//! The DNS exchange is a real one: the query is a DNS message this suite writes byte by byte and
//! the reply is read back off the wire, so what is asserted is the RCODE and the answer count a
//! client reads — not a convenience of the resolver's.
//!
//! The rows differ along what the rule generalises over: how many broker nodes the cluster holds
//! and how many client subnets they are spread over (two nodes over two subnets, four over two —
//! so a subnet carries two nodes — and one node in one subnet), and the access method the names
//! are published for.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::vpc_network;
use smithy_server_runtime::MultiServiceRouter;

// The wire calls every Amazon MSK placement suite of this directory shares, in one copy;
// this suite also reads the account's own network off the engine, so it takes the form of
// the constructor that hands the engine back.
use crate::kafka_ec2_placement_calls::{ec2, emulator_with_engine as emulator, kafka, REGION};
use crate::query_wire::{blocks_of, element, elements, form_encode};

/// The Apache Kafka version every create below asks for: one Amazon MSK still takes for a NEW
/// cluster, since each create has to be admitted.
const KAFKA_VERSION: &str = "3.9.x";

/// The broker instance type every create below asks for.
const INSTANCE_TYPE: &str = "kafka.t3.small";

/// How often a wait below looks again, and how many looks it takes before it gives up: a
/// GENEROUS budget, since what is waited for is a transition the cluster's own record already
/// owes and the only thing a longer wait costs is a slow machine's patience.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);
/// See [`POLL_INTERVAL`]: 600 looks at that interval is half a minute of looking.
const POLLS: usize = 600;

/// The DNS port a resolver of a VPC answers on.
const DNS_PORT: u16 = 53;

/// One row of the table: the cluster's name, how many broker nodes it holds, the client subnet
/// blocks they are spread over, and the bootstrap member the cluster publishes them in.
struct Row {
    case: &'static str,
    name: &'static str,
    brokers: u32,
    /// The VPC block and the client subnet blocks inside it this row's network is built from.
    vpc_cidr: &'static str,
    subnet_cidrs: &'static [&'static str],
    member: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "two broker nodes over two client subnets, on SASL/IAM",
        name: "vpc-names-two",
        brokers: 2,
        vpc_cidr: "10.90.0.0/16",
        subnet_cidrs: &["10.90.1.0/24", "10.90.2.0/24"],
        member: "bootstrapBrokerStringSaslIam",
    },
    Row {
        // More nodes than subnets — and Amazon MSK admits a count that is a multiple of the
        // Availability Zones the client subnets span — so each subnet carries two of them:
        // every node still holds an address of its own.
        case: "four broker nodes over two client subnets",
        name: "vpc-names-four",
        brokers: 4,
        vpc_cidr: "10.91.0.0/16",
        subnet_cidrs: &["10.91.1.0/24", "10.91.2.0/24"],
        member: "bootstrapBrokerStringSaslIam",
    },
    Row {
        case: "one broker node in one client subnet",
        name: "vpc-names-one",
        brokers: 1,
        vpc_cidr: "10.92.0.0/16",
        subnet_cidrs: &["10.92.1.0/24"],
        member: "bootstrapBrokerStringSaslIam",
    },
];

/// Whether `host` is an OWN host of this emulator — one a client that holds nothing of its
/// naming reaches it at: the loopback interface by an address literal, or the single reserved
/// `localhost` label. A name composed UNDER that zone is not one: a resolver answers the
/// reserved label and not labels prepended to it, so such a name is answered only inside this
/// process.
///
/// The core's own reading of that question, which this test target already calls elsewhere
/// (`emulator_server::is_loopback_host`), so the predicate is not written a third time here.
///
/// `pub(crate)` because every suite of this target that asks whose host a published Amazon MSK
/// address carries shares this one reading of it (`cloudformation_provisions_msk_clusters` is
/// the other).
pub(crate) fn names_an_own_host(host: &str) -> bool {
    ::emulator_server::is_loopback_host(host.trim_end_matches('.'))
}

/// The network one row runs over: its VPC and the client subnets, minted by EC2 itself.
struct Network {
    vpc: String,
    subnets: Vec<String>,
}

/// Create that network through EC2's own operations.
async fn ec2_network(router: &MultiServiceRouter, row: &Row) -> Network {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", row.vpc_cidr)]).await,
        "vpcId",
    );
    let zones = ["us-west-2a", "us-west-2b", "us-west-2c"];
    let mut subnets = Vec::new();
    for (index, cidr) in row.subnet_cidrs.iter().enumerate() {
        subnets.push(element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", zones[index % zones.len()]),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    Network { vpc, subnets }
}

/// A `CreateClusterV2` body placing `brokers` brokers in `subnets`, admitting its clients
/// through SASL/IAM over TLS with no public access — the shape an in-VPC client reaches.
fn provisioned_body(name: &str, brokers: u32, subnets: &[String]) -> Value {
    json!({
        "clusterName": name,
        "provisioned": {
            "kafkaVersion": KAFKA_VERSION,
            "numberOfBrokerNodes": brokers,
            "brokerNodeGroupInfo": {
                "instanceType": INSTANCE_TYPE,
                "clientSubnets": subnets,
                "storageInfo": { "ebsStorageInfo": { "volumeSize": 1 } },
                "connectivityInfo": { "publicAccess": { "type": "DISABLED" } },
            },
            "clientAuthentication": {
                "sasl": { "iam": { "enabled": true } },
                "unauthenticated": { "enabled": false },
            },
            "encryptionInfo": { "encryptionInTransit": { "clientBroker": "TLS" } },
        },
    })
}

/// The bootstrap string `member` of the cluster `cluster_arn`, read again until the cluster
/// publishes it or the budget above runs out: a cluster still provisioning has no brokers to
/// bootstrap against, and when it does is a transition the cluster's own record owes.
async fn published_member(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    member: &str,
    case: &str,
) -> Vec<String> {
    let uri = format!("/v1/clusters/{}/bootstrap-brokers", form_encode(cluster_arn));
    let mut last = kafka(router, "GET", &uri, None).await;
    for _ in 0..POLLS {
        if let Some(published) = last.body.get(member).and_then(Value::as_str) {
            if !published.is_empty() {
                return published
                    .split(',')
                    .map(|pair| pair.trim().to_string())
                    .collect();
            }
        }
        tokio::time::sleep(POLL_INTERVAL).await;
        last = kafka(router, "GET", &uri, None).await;
    }
    panic!(
        "case {case:?}: expected the cluster to publish {member}, got {} {}",
        last.status, last.body
    )
}

/// The host and port one published pair spells.
fn split(pair: &str, case: &str) -> (String, u16) {
    let (host, port) = pair
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: {pair:?} is not a hostname:port pair"));
    let port = port
        .parse::<u16>()
        .unwrap_or_else(|_| panic!("case {case:?}: {pair:?} carries no port number"));
    (host.to_string(), port)
}

/// A DNS query for the `A` records of `name`, written as a client writes one: the header with
/// recursion desired and one question, then the name's labels, the type and the class (RFC 1035
/// §4.1).
fn dns_query(name: &str) -> Vec<u8> {
    let mut query: Vec<u8> = vec![
        0x4b, 0x1d, // the id this exchange carries
        0x01, 0x00, // a standard query, recursion desired
        0x00, 0x01, // one question
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    for label in name.split('.').filter(|label| !label.is_empty()) {
        let octets = label.as_bytes();
        query.push(u8::try_from(octets.len()).expect("a label of at most 63 octets"));
        query.extend_from_slice(octets);
    }
    query.push(0);
    // QTYPE A, QCLASS IN.
    query.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]);
    query
}

/// The RESPONSE CODE a reply carries: the low four bits of the second flags octet (RFC 1035
/// §4.1.1).
fn response_code(reply: &[u8]) -> u8 {
    reply.get(3).copied().unwrap_or_default() & 0x0f
}

/// How many records the reply's ANSWER section carries.
fn answer_count(reply: &[u8]) -> u16 {
    u16::from_be_bytes([
        reply.get(6).copied().unwrap_or_default(),
        reply.get(7).copied().unwrap_or_default(),
    ])
}

/// Whether `address` is inside the `/24` block `cidr` names.
///
/// The rows name only `/24` client subnets, so a block's addresses are exactly the ones whose
/// first three octets are the block's — which is what makes this reading enough here.
fn inside(cidr: &str, address: Ipv4Addr) -> bool {
    let Some((network, prefix)) = cidr.split_once('/') else {
        return false;
    };
    let Ok(network) = network.parse::<Ipv4Addr>() else {
        return false;
    };
    prefix == "24" && network.octets()[..3] == address.octets()[..3]
}

/// The cluster `cluster_arn`, read again until Amazon MSK reports it `ACTIVE` — the state the
/// clock owes it after the create — and answered as the LAST read either way.
async fn active_cluster(router: &MultiServiceRouter, cluster_arn: &str, case: &str) -> Value {
    let uri = format!("/api/v2/clusters/{}", form_encode(cluster_arn));
    let mut last = kafka(router, "GET", &uri, None).await;
    for _ in 0..POLLS {
        if last.status == 200
            && last.body.pointer("/clusterInfo/state").and_then(Value::as_str) == Some("ACTIVE")
        {
            return last.body;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
        last = kafka(router, "GET", &uri, None).await;
    }
    panic!(
        "case {case:?}: expected the cluster to reach ACTIVE, got {} {}",
        last.status, last.body
    )
}

/// RULE: every broker node of a provisioned cluster is published under its own
/// `b-<index>` name on the one cluster DNS name they share; each node holds an address EC2
/// assigned it in one of the cluster's client subnets; and inside that VPC the cluster's name
/// answers every one of those addresses, each node's name answers its own, and an index the
/// cluster does not have does not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clusters_broker_names_resolve_to_its_interfaces_inside_the_client_vpc() {
    for row in ROWS {
        let case = row.case;
        let (engine, router) = emulator();
        let network = ec2_network(&router, row).await;

        let created = kafka(
            &router,
            "POST",
            "/api/v2/clusters",
            Some(provisioned_body(row.name, row.brokers, &network.subnets)),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be accepted, got {} {}",
            created.status, created.body
        );
        let cluster_arn = created
            .body
            .get("clusterArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {}", created.body))
            .to_string();
        active_cluster(&router, &cluster_arn, case).await;

        // WHAT THE CLUSTER PUBLISHES: one pair per broker node, each of them the interface the
        // core bound this method's socket on, on the one port the method is published at — the
        // address a client that holds nothing of this emulator's naming can dial, since its own
        // resolver answers no name composed under the zone this emulator announces its names in.
        let pairs = published_member(&router, &cluster_arn, row.member, case).await;
        assert_eq!(
            pairs.len(),
            usize::try_from(row.brokers).unwrap_or_default(),
            "case {case:?}: expected one pair per broker node, got {pairs:?}"
        );
        let mut ports: BTreeSet<u16> = BTreeSet::new();
        let mut published_hosts: BTreeSet<String> = BTreeSet::new();
        for pair in &pairs {
            let (host, port) = split(pair, case);
            assert!(
                names_an_own_host(&host) && port > 0,
                "case {case:?}: expected a host:port this emulator accepts connections at, got \
                 {pair:?}"
            );
            ports.insert(port);
            published_hosts.insert(host.to_ascii_lowercase());
        }
        assert_eq!(
            ports.len(),
            1,
            "case {case:?}: expected the access method's one port in every pair, got {ports:?}"
        );
        assert_eq!(
            published_hosts.len(),
            1,
            "case {case:?}: expected the one interface this emulator accepts on in every pair, \
             got {published_hosts:?}"
        );

        // WHERE THOSE NODES SIT: one elastic network interface per broker node, in the service
        // that OWNS network interfaces — so the addresses the names resolve to are ones EC2
        // itself assigned out of the client subnets' blocks.
        let interfaces = ec2(
            &router,
            "DescribeNetworkInterfaces",
            &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &network.vpc)],
        )
        .await;
        let held: Vec<String> = blocks_of(&interfaces, "item")
            .iter()
            .filter_map(|item| {
                let address = elements(item, "privateIpAddress").first().cloned()?;
                Some(address)
            })
            .collect();
        let mut addresses: Vec<Ipv4Addr> = Vec::new();
        for address in &held {
            let parsed = address
                .parse::<Ipv4Addr>()
                .unwrap_or_else(|_| panic!("case {case:?}: {address:?} is not an IPv4 address"));
            assert!(
                row.subnet_cidrs.iter().any(|cidr| inside(cidr, parsed)),
                "case {case:?}: expected {address:?} inside one of the client subnets \
                 {:?}, got {interfaces}",
                row.subnet_cidrs
            );
            addresses.push(parsed);
        }
        assert_eq!(
            addresses.len(),
            usize::try_from(row.brokers).unwrap_or_default(),
            "case {case:?}: expected one network interface per broker node in EC2's own \
             inventory, got {held:?}"
        );

        // And the cluster REPORTS those interfaces as its nodes': what `ListNodes` says about a
        // broker is what the owner of network interfaces holds for it.
        let listed = kafka(
            &router,
            "GET",
            &format!("/v1/clusters/{}/nodes", form_encode(&cluster_arn)),
            None,
        )
        .await;
        let reported: BTreeSet<String> = listed
            .body
            .pointer("/nodeInfoList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|node| {
                node.pointer("/brokerNodeInfo/clientVpcIpAddress")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert_eq!(
            reported,
            held.iter().cloned().collect::<BTreeSet<String>>(),
            "case {case:?}: expected the cluster to report the addresses its interfaces hold, \
             got {} ",
            listed.body
        );

        // WHAT THE NODES ARE NAMED: `ListNodes` reports each broker's own name — its `b-<index>`
        // label on the ONE cluster DNS name every node of the cluster shares — which is the name
        // the DNS of the client VPC then answers below.
        let node_names: Vec<String> = listed
            .body
            .pointer("/nodeInfoList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|node| {
                node.pointer("/brokerNodeInfo/endpoints")
                    .and_then(Value::as_array)?
                    .first()?
                    .as_str()
                    .map(str::to_string)
            })
            .collect();
        assert_eq!(
            node_names.len(),
            usize::try_from(row.brokers).unwrap_or_default(),
            "case {case:?}: expected one endpoint name per broker node, got {node_names:?}"
        );
        let mut labels: Vec<String> = Vec::new();
        let mut shared: BTreeSet<String> = BTreeSet::new();
        for name in &node_names {
            let (label, rest) = name.split_once('.').unwrap_or_else(|| {
                panic!("case {case:?}: expected a per-broker DNS name, got {name:?}")
            });
            labels.push(label.to_string());
            shared.insert(rest.to_string());
        }
        labels.sort();
        assert_eq!(
            labels,
            (1..=row.brokers)
                .map(|id| format!("b-{id}"))
                .collect::<Vec<String>>(),
            "case {case:?}: expected the broker index labels of the cluster's nodes, got \
             {node_names:?}"
        );
        assert_eq!(
            shared.len(),
            1,
            "case {case:?}: every broker name must share ONE cluster DNS name, got {shared:?}"
        );
        // And the names the cluster REPORTS are its nodes' identities rather than the host of a
        // pair: a client inside this VPC resolves them below, while the pairs above carry the
        // address this emulator accepts connections at.
        assert!(
            published_hosts.is_disjoint(
                &node_names
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect::<BTreeSet<String>>()
            ),
            "case {case:?}: expected the published pairs {pairs:?} to carry no node name, got \
             {published_hosts:?} beside {node_names:?}"
        );
        let cluster_dns_name = shared
            .iter()
            .next()
            .cloned()
            .expect("the one shared cluster DNS name");

        // INSIDE THE VPC: the resolver a client attached to that VPC is served by. Its own
        // interface is created the same way the brokers' were, so the query comes from a client
        // really on that network.
        let client_interface = element(
            &ec2(
                &router,
                "CreateNetworkInterface",
                &[
                    ("SubnetId", network.subnets[0].as_str()),
                    ("Description", "the in-VPC client of this suite"),
                ],
            )
            .await,
            "networkInterfaceId",
        );
        let inside_vpc =
            vpc_network::attachment_of(&*engine, REGION, std::slice::from_ref(&client_interface))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected an attachment for {client_interface}")
                });
        let resolver = inside_vpc
            .resolver()
            .unwrap_or_else(|| panic!("case {case:?}: the VPC answers DNS at an address of its own"));

        // The CLUSTER name answers every broker node of the cluster.
        let answered: BTreeSet<IpAddr> = inside_vpc
            .addresses_of(&cluster_dns_name)
            .into_iter()
            .collect();
        assert_eq!(
            answered,
            addresses.iter().copied().map(IpAddr::V4).collect(),
            "case {case:?}: expected {cluster_dns_name:?} to answer every broker's address \
             {addresses:?}, got {answered:?}"
        );
        // Each NODE's name answers exactly its own address, and the answers together are the
        // cluster's whole set.
        let mut per_node: BTreeSet<IpAddr> = BTreeSet::new();
        for name in &node_names {
            let one = inside_vpc.addresses_of(name);
            assert_eq!(
                one.len(),
                1,
                "case {case:?}: expected {name:?} to answer exactly its own address, got {one:?}"
            );
            assert!(
                answered.contains(&one[0]),
                "case {case:?}: expected {name:?} to answer one of the cluster's addresses \
                 {answered:?}, got {one:?}"
            );
            assert!(
                per_node.insert(one[0]),
                "case {case:?}: two broker names answered the same address {:?}",
                one[0]
            );
        }
        assert_eq!(
            per_node, answered,
            "case {case:?}: the per-node answers together must be the cluster's own set"
        );

        // On the WIRE, as a client reads it: the cluster's name is answered with one record per
        // broker node, and a broker index the cluster does not have does not exist at all.
        let served = inside_vpc
            .dns_reply(resolver, DNS_PORT, &dns_query(&cluster_dns_name))
            .unwrap_or_else(|| panic!("case {case:?}: the VPC's resolver must answer the query"));
        assert_eq!(
            (response_code(&served), answer_count(&served)),
            (0, u16::try_from(row.brokers).unwrap_or_default()),
            "case {case:?}: expected the cluster name to be answered with one record per \
             broker, got code {} with {} record(s)",
            response_code(&served),
            answer_count(&served)
        );
        let unlisted = format!("b-{}.{cluster_dns_name}", row.brokers + 1);
        let refused = inside_vpc
            .dns_reply(resolver, DNS_PORT, &dns_query(&unlisted))
            .unwrap_or_else(|| panic!("case {case:?}: the VPC's resolver must answer the query"));
        assert_eq!(
            (response_code(&refused), answer_count(&refused)),
            (3, 0),
            "case {case:?}: expected {unlisted:?} to be answered NXDOMAIN with no records, got \
             code {} with {} record(s)",
            response_code(&refused),
            answer_count(&refused)
        );
        assert!(
            inside_vpc.addresses_of(&unlisted).is_empty(),
            "case {case:?}: expected {unlisted:?} to resolve to nothing"
        );
    }
}
