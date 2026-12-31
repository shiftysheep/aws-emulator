// SPDX-License-Identifier: CC0-1.0

//! Whether the WAIT a client is in after creating a domain converges on the read it takes
//! next, driven over the real wire path: a `restJson1` request through the multi-service
//! router into the mounted service, so what is asserted is what a polling client sees.
//!
//! ONE rule:
//!
//! > the window the clock owes a domain's provisioning is no longer than the gap a waiting
//! > client leaves between two reads of it (`READINESS_POLL_INTERVAL`), so a client that
//! > creates a domain and polls `DescribeDomain` for the pair it waits for — the
//! > configuration no longer being processed, with an address published — reads that pair on
//! > the look it takes after ONE such interval, while the create's own answer still reports
//! > the provisioning in flight.
//!
//! Why the window has two bounds rather than one is what this suite pins from the OUTSIDE:
//! [`super::readiness_on_the_next_call`] is the axis of the lower one (a domain rests in the
//! status its create answered with, so the state is observable at all), and this suite is the
//! axis of the upper one (a window longer than a waiting client's own poll interval is one
//! every read of a short wait falls inside, so the wait ends in a give-up rather than in the
//! settled descriptor).
//!
//! Nothing here sleeps for a span outside a poll loop, asserts on the wall clock or bounds a
//! wait by a timeout: what is asserted is how many READS the wait takes, and that count
//! cannot depend on how fast the host runs. The first read is taken straight after the create
//! and the second after one poll interval, which is at least one interval after the create
//! that started the window — so on a slow host the domain is settled by the first read and on
//! a fast one by the second, and the bound holds either way.
//!
//! The rows span what the rule generalises over — what the create CARRIES — because the
//! window is a property of the create and not of the configuration it names; the harness
//! comes from [`super::domain_lifecycle`] and this suite adds no second copy of it.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    PROCESSING_STATUS_ACTIVE, PROCESSING_STATUS_CREATING, READINESS_POLL_INTERVAL,
};

use super::domain_lifecycle::{baseline_create, publishes_an_address, Emulator};

/// How many reads a client's readiness wait may take before the domain is reported settled:
/// the one it takes straight after the create, and the one it takes after waiting a single
/// poll interval.
const READS_ALLOWED: usize = 2;

/// One create a waiting client makes: the name a failure reports it by, the domain it mints
/// and the `CreateDomain` body it sends.
struct Row {
    case: &'static str,
    domain: &'static str,
    body: Value,
}

/// The rows: what the create carries, which is what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create that names nothing but the domain",
            domain: "waiting-bare",
            body: json!({}),
        },
        Row {
            case: "a create carrying every option container",
            domain: "waiting-baseline",
            body: baseline_create("waiting-baseline"),
        },
        Row {
            case: "a single-node domain reached over HTTPS only",
            domain: "waiting-single-node",
            body: json!({
                "EngineVersion": "OpenSearch_2.11",
                "ClusterConfig": {
                    "InstanceType": "t3.small.search",
                    "InstanceCount": 1,
                    "DedicatedMasterEnabled": false,
                    "ZoneAwarenessEnabled": false,
                },
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
                "DomainEndpointOptions": { "EnforceHTTPS": true },
            }),
        },
        Row {
            case: "a cluster of several nodes with dedicated masters",
            domain: "waiting-cluster",
            body: json!({
                "ClusterConfig": {
                    "InstanceType": "r6g.large.search",
                    "InstanceCount": 3,
                    "DedicatedMasterEnabled": true,
                    "DedicatedMasterType": "r6g.large.search",
                    "DedicatedMasterCount": 3,
                    "ZoneAwarenessEnabled": true,
                    "ZoneAwarenessConfig": { "AvailabilityZoneCount": 3 },
                },
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 20 },
            }),
        },
        Row {
            case: "a domain placed in a VPC, which publishes its addresses as hosts",
            domain: "waiting-in-a-vpc",
            body: json!({
                "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
                "VPCOptions": {
                    "SubnetIds": ["subnet-0123456789abcdef0"],
                    "SecurityGroupIds": ["sg-0123456789abcdef0"],
                },
            }),
        },
        Row {
            case: "a legacy Elasticsearch domain",
            domain: "waiting-elasticsearch",
            body: json!({
                "EngineVersion": "Elasticsearch_7.10",
                "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            }),
        },
    ]
}

/// `CreateDomain` for a row, asserting it was accepted, and the `DomainStatus` it answered.
async fn created(emulator: &Emulator, row: &Row) -> Value {
    let mut body = row.body.clone();
    body["DomainName"] = json!(row.domain);
    let answer = emulator.create(body).await;
    assert_eq!(
        answer.status, 200,
        "case {}: expected 200 from CreateDomain, got {} with {:?}",
        row.case, answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// The `DomainStatus` `DescribeDomain` reports for `domain` — ONE read of a client's wait.
async fn read(emulator: &Emulator, domain: &str, case: &str) -> Value {
    let answer = emulator.describe(domain).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from DescribeDomain, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// Whether a `DomainStatus` reports the pair a readiness wait polls for: the configuration
/// no longer being processed, with an address published.
fn settled(status: &Value) -> bool {
    status["Processing"].as_bool() == Some(false) && publishes_an_address(status)
}

/// RULE: a client that creates a domain and polls it at the interval a readiness wait leaves
/// between two reads is answered the settled descriptor within those two reads, and the
/// create it is waiting on still answered the provisioning in flight.
#[tokio::test]
async fn a_readiness_wait_converges_within_one_poll_interval_of_the_create() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;

        // The lower bound of the window, read off the create's own answer, which is decided
        // before that call returns and so depends on nothing the host does afterwards: the
        // domain exists, the service is provisioning it, and no address is published for a
        // cluster that is not up.
        let accepted = created(&emulator, &row).await;
        assert_eq!(
            (
                accepted["Created"].as_bool(),
                accepted["Processing"].as_bool(),
                accepted["DomainProcessingStatus"].as_str(),
                publishes_an_address(&accepted),
            ),
            (Some(true), Some(true), Some(PROCESSING_STATUS_CREATING), false),
            "case {case}: the create answers the status its provisioning rests in, got \
             {accepted:?}"
        );

        // The upper bound: the wait a client is now in, polled the way that client polls it.
        let mut reads = 0_usize;
        let converged = loop {
            reads += 1;
            let status = read(&emulator, row.domain, case).await;
            if settled(&status) {
                break status;
            }
            assert!(
                reads < READS_ALLOWED,
                "case {case}: the readiness wait did not converge within {READS_ALLOWED} \
                 reads taken {interval:?} apart, last read {status:?}",
                interval = READINESS_POLL_INTERVAL
            );
            tokio::time::sleep(READINESS_POLL_INTERVAL).await;
        };

        // What that read answers is the provisioned domain: active, nothing in flight, and
        // the address a client was waiting for in order to send index and search requests.
        assert_eq!(
            (
                converged["Created"].as_bool(),
                converged["Processing"].as_bool(),
                converged["DomainProcessingStatus"].as_str(),
            ),
            (Some(true), Some(false), Some(PROCESSING_STATUS_ACTIVE)),
            "case {case}: the read the wait converged on reports the provisioned domain, got \
             {converged:?}"
        );
        assert!(
            publishes_an_address(&converged),
            "case {case}: the read the wait converged on publishes the address the client \
             waited for, got {converged:?}"
        );
    }
}
