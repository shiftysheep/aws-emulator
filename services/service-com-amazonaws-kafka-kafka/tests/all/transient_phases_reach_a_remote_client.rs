// SPDX-License-Identifier: CC0-1.0

//! What a client that is NOT in this process reads back from a resource this
//! service has just put into a non-terminal status.
//!
//! RULE under test: a resource this service reports in a non-terminal status
//! (`CREATING`, `UPDATING`, `DELETING`, `REJECTING`) stays in that status for a
//! span long enough that the NEXT CALL its client makes still reads it — every
//! clock-owed span of this service is one span, above the round trip of that next
//! call and below the window a client polling for the terminal value allows. A
//! span under that round trip is a status no client of the served emulator can
//! ever observe: the announcing call names a phase that is already over by the
//! time the caller asks about it, so every precondition that exists BECAUSE the
//! resource is still settling (a bootstrap-broker read refused during bring-up, a
//! second change refused while the first rolls out) is bypassed and served
//! instead.
//!
//! The rows span what the rule generalises over:
//!
//! * the pure row set covers EVERY clock-owed span this service owes, whichever
//!   resource it belongs to and whichever direction it moves in — a cluster's
//!   activation, update and removal, a topic's activation and removal, a
//!   channel's activation, update and removal, a VPC connection's placement and
//!   its rejection, a replicator's activation, a configuration's removal and a
//!   node restart — because the bound belongs to the span itself rather than to
//!   any one resource;
//! * the end-to-end row sets drive one transition of each resource FAMILY whose
//!   phase a client acts on — a cluster being created, a cluster applying an
//!   accepted change, a channel rolling a destination change out, and a
//!   replicator being stood up — through the HTTP surface, with no stored instant
//!   held: the call right after the announcing one is the client's own next call.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: the pure rows
//! compare constants, and every wait polls for the CONDITION under a deadline far
//! longer than any span this service owes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_kafka_kafka::state::{
    BROKER_REBOOT_DELAY, CHANNEL_ACTIVATION_DELAY, CHANNEL_DELETION_DELAY, CHANNEL_UPDATE_DELAY,
    CLOCK_OWED_SPAN, CLUSTER_ACTIVATION_DELAY, CLUSTER_DELETION_DELAY, CLUSTER_UPDATE_DELAY,
    CONFIGURATION_DELETION_DELAY, REPLICATOR_ACTIVATION_DELAY, TOPIC_ACTIVATION_DELAY,
    TOPIC_DELETION_DELAY, VPC_CONNECTION_ACTIVATION_DELAY, VPC_CONNECTION_REJECTION_DELAY,
};

use crate::kafka_harness::{
    pct, poll_until_active, poll_until_channel_active, ClusterRequest, Emulator, Reply,
    ACCOUNT, CLIENT_NEXT_CALL_ROUND_TRIP, LONGEST_SPAN, REGION,
};

/// How long a poll below waits for the value the clock owes a resource: far longer
/// than any span this service owes, so the deadline says nothing about how fast the
/// host runs.
const SETTLED_DEADLINE: Duration = Duration::from_secs(60);

/// The cadence an unsettled resource is re-read at — a probing interval, not a
/// bound on the transition. `std::thread::sleep` between probes because the
/// workspace's tokio carries no timer feature and nothing else has to make progress
/// here, exactly as the harness's own polls wait.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The role a replicator and a channel assume; any role ARN does, and with no IAM
/// mounted nothing reports one unassumable.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/msk-phases";

/// RULE: every clock-owed span of this service outlasts the round trip of the next
/// call the client that started the transition makes, and still settles inside the
/// window a polling client allows.
#[test]
fn every_clock_owed_span_of_this_service_reaches_a_remote_client() {
    // One row per span this service owes, across every resource it holds and both
    // directions each of them moves in.
    let rows: &[(&str, Duration)] = &[
        ("the span itself", CLOCK_OWED_SPAN),
        ("a cluster's activation", CLUSTER_ACTIVATION_DELAY),
        ("a cluster's update", CLUSTER_UPDATE_DELAY),
        ("a cluster's removal", CLUSTER_DELETION_DELAY),
        ("a node restart", BROKER_REBOOT_DELAY),
        ("a topic's activation", TOPIC_ACTIVATION_DELAY),
        ("a topic's removal", TOPIC_DELETION_DELAY),
        ("a channel's activation", CHANNEL_ACTIVATION_DELAY),
        ("a channel's update", CHANNEL_UPDATE_DELAY),
        ("a channel's removal", CHANNEL_DELETION_DELAY),
        (
            "a VPC connection's placement",
            VPC_CONNECTION_ACTIVATION_DELAY,
        ),
        (
            "a VPC connection's rejection",
            VPC_CONNECTION_REJECTION_DELAY,
        ),
        ("a replicator's activation", REPLICATOR_ACTIVATION_DELAY),
        ("a configuration's removal", CONFIGURATION_DELETION_DELAY),
    ];
    for (case, span) in rows {
        assert!(
            *span >= CLIENT_NEXT_CALL_ROUND_TRIP,
            "case {case:?}: expected a span of at least {CLIENT_NEXT_CALL_ROUND_TRIP:?}, so the \
             next call the client that started the transition makes still reads the non-terminal \
             status and is refused what that status refuses, got {span:?}"
        );
        assert!(
            *span <= LONGEST_SPAN,
            "case {case:?}: expected a span of at most {LONGEST_SPAN:?}, so a client polling for \
             the terminal value reaches it well inside the window it allows, got {span:?}"
        );
    }
}

/// RULE, for a cluster being brought up: whichever call creates it, the cluster
/// reads `CREATING` on the client's own next call — with the bring-up refusals that
/// go with it — and reports `ACTIVE` once the clock owes it, with no stored instant
/// touched by this suite.
#[tokio::test]
async fn a_created_cluster_is_still_creating_on_the_clients_next_call() {
    // The rows differ along WHICH create stands the cluster up and which kind of
    // cluster it mints: the v1 provisioned create, the v2 provisioned create and
    // the v2 serverless create, whose brokers MSK provisions itself.
    let rows: &[(&str, &str, bool)] = &[
        ("a provisioned cluster created by CreateCluster", "phase-v1", false),
        ("a provisioned cluster created by CreateClusterV2", "phase-v2", false),
        ("a serverless cluster created by CreateClusterV2", "phase-serverless", true),
    ];
    let emulator = Emulator::new();
    for (case, name, serverless) in rows {
        let arn = match serverless {
            false if *name == "phase-v1" => emulator.create_ok(&ClusterRequest::named(name)).await,
            false => {
                let created = emulator
                    .create_cluster_v2(json!({
                        "clusterName": name,
                        "provisioned": {
                            "kafkaVersion": "3.9.x",
                            "numberOfBrokerNodes": 2,
                            "brokerNodeGroupInfo": {
                                "instanceType": "kafka.m5.large",
                                "clientSubnets": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"],
                                "securityGroups": ["sg-0a1b2c3d"],
                                "storageInfo": { "ebsStorageInfo": { "volumeSize": 10 } },
                            },
                        },
                    }))
                    .await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: expected the create to be accepted, got {} {}",
                    created.status, created.body
                );
                created
                    .at("/clusterArn")
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: the create returned no clusterArn"))
                    .to_string()
            }
            true => {
                emulator
                    .create_serverless_ok(name, &[vec!["subnet-0a1b2c3d", "subnet-0a1b2c3e"]], None)
                    .await
            }
        };

        // The client's OWN NEXT CALL — nothing held, nothing slept for.
        let described = emulator.describe_v2(&arn).await;
        assert_eq!(
            described.at("/clusterInfo/state").as_str(),
            Some("CREATING"),
            "case {case:?}: expected the cluster still CREATING on the next call its client \
             makes, got {}",
            described.body
        );

        // And the refusal that phase exists for: a cluster whose brokers are not up
        // publishes no bootstrap address.
        let brokers = emulator.bootstrap_brokers(&arn).await;
        assert_eq!(
            (brokers.status, brokers.error_code(), brokers.error_message()),
            (
                400,
                "BadRequestException",
                "You can't get bootstrap broker nodes for a cluster in CREATING state."
            ),
            "case {case:?}: expected GetBootstrapBrokers to be refused while the cluster is \
             CREATING, got {} {}",
            brokers.status,
            brokers.body
        );

        // The clock, not this suite, is what ends the phase.
        poll_until_cluster_v2_active(&emulator, &arn, case).await;
    }
}

/// One row of [`an_accepted_cluster_update_is_still_updating_on_the_clients_next_call`]:
/// the update that files the operation, how it is called, and the body it carries
/// over the version the cluster will accept its next change from.
struct ClusterUpdateRow {
    case: &'static str,
    method: &'static str,
    /// The path under `/v1/clusters/{ClusterArn}` the operation is bound to.
    suffix: &'static str,
    body: fn(&str) -> Value,
}

/// RULE, for a cluster applying an accepted change: the change is an asynchronous
/// cluster operation, so the cluster reads `UPDATING` under the operation it handed
/// back on the client's own next call — and the delete that phase refuses is
/// refused — before the clock returns it to `ACTIVE`.
#[tokio::test]
async fn an_accepted_cluster_update_is_still_updating_on_the_clients_next_call() {
    // The rows differ along WHICH update filed the operation, so the phase belongs
    // to the family of cluster changes rather than to one route.
    let rows: &[ClusterUpdateRow] = &[
        ClusterUpdateRow {
            case: "UpdateMonitoring",
            method: "PUT",
            suffix: "/monitoring",
            body: |version| {
                json!({ "currentVersion": version, "enhancedMonitoring": "PER_BROKER" })
            },
        },
        ClusterUpdateRow {
            case: "UpdateBrokerType",
            method: "PUT",
            suffix: "/nodes/type",
            body: |version| {
                json!({ "currentVersion": version, "targetInstanceType": "kafka.m5.xlarge" })
            },
        },
        ClusterUpdateRow {
            case: "UpdateSecurity",
            method: "PATCH",
            suffix: "/security",
            body: |version| {
                json!({
                    "currentVersion": version,
                    "encryptionInfo": { "encryptionInTransit": { "clientBroker": "TLS" } },
                })
            },
        },
    ];
    let emulator = Emulator::new();
    for ClusterUpdateRow {
        case,
        method,
        suffix,
        body,
    } in rows
    {
        let arn = emulator
            .create_ok(&ClusterRequest::named(&format!(
                "phase-update-{}",
                case.to_lowercase()
            )))
            .await;
        let version = poll_until_active(&emulator, &arn, case).await;

        let accepted = emulator
            .call(
                method,
                &format!("/v1/clusters/{}{suffix}", pct(&arn)),
                Some(body(&version)),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected the update to be accepted, got {} {}",
            accepted.status, accepted.body
        );
        let operation = accepted.body["clusterOperationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the update handed back no operation ARN"))
            .to_string();

        // The client's OWN NEXT CALL.
        let described = emulator.describe(&arn).await;
        assert_eq!(
            (
                described.at("/clusterInfo/state").as_str(),
                described.at("/clusterInfo/activeOperationArn").as_str(),
            ),
            (Some("UPDATING"), Some(operation.as_str())),
            "case {case:?}: expected the cluster still UPDATING under the operation it handed \
             back on the next call its client makes, got {}",
            described.body
        );

        // And the refusal that phase exists for: a cluster with work in flight is
        // not one a delete is accepted from.
        let deleted = emulator
            .call("DELETE", &format!("/v1/clusters/{}", pct(&arn)), None)
            .await;
        assert_eq!(
            (deleted.status, deleted.error_code(), deleted.error_message()),
            (
                400,
                "BadRequestException",
                "You can't delete cluster in UPDATING state."
            ),
            "case {case:?}: expected DeleteCluster to be refused while the change rolls out, got \
             {} {}",
            deleted.status,
            deleted.body
        );

        poll_until_active(&emulator, &arn, case).await;
    }
}

/// RULE, for a channel rolling a destination change out: the channel reads
/// `UPDATING` on the client's own next call, so the overlapping change that phase
/// refuses is refused rather than applied behind the first.
#[tokio::test]
async fn an_accepted_channel_update_is_still_updating_on_the_clients_next_call() {
    // The rows differ along the value the accepted change carries — each published
    // bound of the documented range (`smithy_query(query="shape",
    // shape="S3DestinationUpdate")`: "Allowed range: 300 to 900") and a value
    // between them — so the phase is the update's and not one value's.
    let rows: &[(&str, i64)] = &[
        ("at the documented floor", 300),
        ("between the documented bounds", 450),
        ("at the documented ceiling", 900),
    ];
    let emulator = Emulator::new();
    let cluster = emulator
        .create_ok(&ClusterRequest {
            kafka_version: "3.9.x",
            instance_type: "express.m7g.large",
            ..ClusterRequest::named("phase-channels")
        })
        .await;
    poll_until_active(&emulator, &cluster, "phase-channels").await;

    for (index, (case, seconds)) in rows.iter().enumerate() {
        let created = emulator
            .create_channel(
                &cluster,
                json!({
                    "channelName": format!("phase-channel-{index}"),
                    "topicConfigurationList": [{
                        "recordConverter": { "valueConverter": "JSON" },
                        "topicArn":
                            format!("arn:aws:kafka:{REGION}:{ACCOUNT}:topic/phases/orders"),
                    }],
                    "s3DestinationConfiguration": {
                        "dataFreshnessInSeconds": 600,
                        "deadLetterQueueS3": { "bucketArn": "arn:aws:s3:::msk-phase-dlq" },
                        "serviceExecutionRoleArn": ROLE_ARN,
                        "storage": {
                            "bucketArn": "arn:aws:s3:::msk-phase-records",
                            "compressionType": "NONE",
                            "storageClass": "STANDARD",
                            "outputPrefix": "records/",
                        },
                    },
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateChannel to be accepted, got {} {}",
            created.status, created.body
        );
        let channel = created
            .at("/channelArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateChannel returned no channelArn"))
            .to_string();
        poll_until_channel_active(&emulator, &cluster, &channel, case).await;

        let accepted = update_channel(&emulator, &cluster, &channel, *seconds).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected UpdateChannel to be accepted, got {} {}",
            accepted.status, accepted.body
        );

        // The client's OWN NEXT CALL.
        let described = emulator.describe_channel(&cluster, &channel).await;
        assert_eq!(
            described.at("/status").as_str(),
            Some("UPDATING"),
            "case {case:?}: expected the channel still UPDATING on the next call its client \
             makes, got {}",
            described.body
        );

        // And the refusal that phase exists for: a change already rolling out is
        // never silently replaced by one submitted behind it.
        let behind = update_channel(&emulator, &cluster, &channel, 601).await;
        assert_eq!(
            (behind.status, behind.error_code(), behind.error_message()),
            (
                400,
                "BadRequestException",
                "Channel cannot be updated in state UPDATING. Channel must be in ACTIVE state to \
                 be updated."
            ),
            "case {case:?}: expected an update made behind the first to be refused on the \
             channel's status, got {} {}",
            behind.status,
            behind.body
        );

        let settled = poll_until_channel_active(&emulator, &cluster, &channel, case).await;
        assert_eq!(
            settled
                .at("/s3DestinationConfiguration/dataFreshnessInSeconds")
                .as_i64(),
            Some(*seconds),
            "case {case:?}: expected the accepted value to stand once the channel is back in \
             service, got {}",
            settled.body
        );
    }
}

/// RULE, for a replicator being stood up: it reads `CREATING` on the client's own
/// next call — with the configuration change that phase refuses refused — and
/// reaches `RUNNING` once the clock owes it, after which an accepted change is
/// reported `UPDATING` on the next call in turn.
#[tokio::test]
async fn a_created_replicator_is_still_creating_on_the_clients_next_call() {
    // The rows differ along how many replications the replicator spans and which
    // direction the accepted change addresses, so the phase belongs to the
    // replicator rather than to one setup.
    let rows: &[(&str, &str, bool)] = &[
        ("one replication", "phase-repl-one", false),
        ("both directions", "phase-repl-both", true),
    ];
    let emulator = Emulator::new();
    let source = emulator
        .create_ok(&ClusterRequest::named("phase-repl-source"))
        .await;
    let target = emulator
        .create_ok(&ClusterRequest::named("phase-repl-target"))
        .await;
    poll_until_active(&emulator, &source, "phase-repl-source").await;
    poll_until_active(&emulator, &target, "phase-repl-target").await;

    for (case, name, bidirectional) in rows {
        let mut flows = vec![replication_info(&source, &target)];
        if *bidirectional {
            flows.push(replication_info(&target, &source));
        }
        let created = emulator
            .call(
                "POST",
                "/replication/v1/replicators",
                Some(json!({
                    "replicatorName": name,
                    "serviceExecutionRoleArn": ROLE_ARN,
                    "kafkaClusters": [
                        kafka_cluster(&source),
                        kafka_cluster(&target),
                    ],
                    "replicationInfoList": flows,
                })),
            )
            .await;
        assert_eq!(
            (created.status, created.at("/replicatorState").as_str()),
            (200, Some("CREATING")),
            "case {case:?}: expected CreateReplicator to answer the state it starts the \
             replicator in, got {} {}",
            created.status,
            created.body
        );
        let replicator = created
            .at("/replicatorArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateReplicator returned no replicatorArn"))
            .to_string();

        // The client's OWN NEXT CALL.
        let described = describe_replicator(&emulator, &replicator).await;
        assert_eq!(
            described.at("/replicatorState").as_str(),
            Some("CREATING"),
            "case {case:?}: expected the replicator still CREATING on the next call its client \
             makes, got {}",
            described.body
        );

        // And the refusal that phase exists for: a replicator still being stood up
        // takes no configuration change.
        let version = described
            .at("/currentVersion")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: DescribeReplicator reported no version"))
            .to_string();
        let early = update_replication_info(
            &emulator,
            &replicator,
            json!({
                "currentVersion": version,
                "sourceKafkaClusterArn": source,
                "targetKafkaClusterArn": target,
                "topicReplication": {
                    "topicsToReplicate": ["orders\\..*"],
                    "topicsToExclude": [],
                    "detectAndCopyNewTopics": true,
                    "copyTopicConfigurations": true,
                    "copyAccessControlListsForTopics": false,
                },
            }),
        )
        .await;
        assert_eq!(
            (early.status, early.error_code()),
            (400, "BadRequestException"),
            "case {case:?}: expected a configuration change to be refused while the replicator \
             is CREATING, got {} {}",
            early.status,
            early.body
        );

        // The clock, not this suite, is what ends the phase.
        let running = poll_until_replicator_reports(&emulator, &replicator, "RUNNING", case).await;
        let version = running
            .at("/currentVersion")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a RUNNING replicator reported no version"))
            .to_string();

        // And the same rule for the phase an accepted change puts it in.
        let accepted = update_replication_info(
            &emulator,
            &replicator,
            json!({
                "currentVersion": version,
                "sourceKafkaClusterArn": source,
                "targetKafkaClusterArn": target,
                "topicReplication": {
                    "topicsToReplicate": ["orders\\..*"],
                    "topicsToExclude": [],
                    "detectAndCopyNewTopics": true,
                    "copyTopicConfigurations": true,
                    "copyAccessControlListsForTopics": false,
                },
            }),
        )
        .await;
        assert_eq!(
            (accepted.status, accepted.at("/replicatorState").as_str()),
            (200, Some("UPDATING")),
            "case {case:?}: expected the accepted change to answer the state it leaves the \
             replicator in, got {} {}",
            accepted.status,
            accepted.body
        );
        let described = describe_replicator(&emulator, &replicator).await;
        assert_eq!(
            described.at("/replicatorState").as_str(),
            Some("UPDATING"),
            "case {case:?}: expected the replicator still UPDATING on the next call its client \
             makes, got {}",
            described.body
        );

        let settled = poll_until_replicator_reports(&emulator, &replicator, "RUNNING", case).await;
        assert_eq!(
            settled
                .at("/replicationInfoList/0/topicReplication/topicsToReplicate")
                .as_array()
                .map(Vec::len),
            Some(1),
            "case {case:?}: expected the accepted change to stand once the replicator is running \
             again, got {}",
            settled.body
        );
    }
}

/// Poll `DescribeClusterV2` until the cluster reports `ACTIVE` — the reader that
/// serves both cluster kinds, where the harness's own cluster poll reads the
/// provisioned-only `DescribeCluster`.
///
/// Waits for the CONDITION rather than for a span, under the same generous deadline
/// every poll of this suite allows.
async fn poll_until_cluster_v2_active(emulator: &Emulator, arn: &str, case: &str) {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    loop {
        let described = emulator.describe_v2(arn).await;
        if described.at("/clusterInfo/state").as_str() == Some("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster never reported ACTIVE, last read {} {}",
            described.status,
            described.body
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The `KafkaClusters` entry that names the Amazon MSK cluster `arn`.
fn kafka_cluster(arn: &str) -> Value {
    json!({
        "amazonMskCluster": { "mskClusterArn": arn },
        "vpcConfig": {
            "subnetIds": ["subnet-aaaaaaaaaaaaaaaaa", "subnet-bbbbbbbbbbbbbbbbb"],
            "securityGroupIds": ["sg-aaaaaaaaaaaaaaaaa"],
        },
    })
}

/// One `ReplicationInfo` from `source` to `target`.
fn replication_info(source: &str, target: &str) -> Value {
    json!({
        "sourceKafkaClusterArn": source,
        "targetKafkaClusterArn": target,
        "targetCompressionType": "NONE",
        "consumerGroupReplication": { "consumerGroupsToReplicate": [".*"] },
        "topicReplication": { "topicsToReplicate": [".*"] },
    })
}

/// `UpdateChannel` on `channel_arn`, asking for `seconds` of S3 buffering — the
/// model binds it to `PUT /v1/clusters/{ClusterArn}/channels/{ChannelArn}`.
async fn update_channel(
    emulator: &Emulator,
    cluster_arn: &str,
    channel_arn: &str,
    seconds: i64,
) -> Reply {
    emulator
        .call(
            "PUT",
            &format!(
                "/v1/clusters/{}/channels/{}",
                pct(cluster_arn),
                pct(channel_arn)
            ),
            Some(json!({ "s3DestinationUpdate": { "dataFreshnessInSeconds": seconds } })),
        )
        .await
}

/// `DescribeReplicator`: `GET /replication/v1/replicators/{ReplicatorArn}`.
async fn describe_replicator(emulator: &Emulator, arn: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/replication/v1/replicators/{}", pct(arn)),
            None,
        )
        .await
}

/// `UpdateReplicationInfo`:
/// `PUT /replication/v1/replicators/{ReplicatorArn}/replication-info`.
async fn update_replication_info(emulator: &Emulator, arn: &str, body: Value) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/replication/v1/replicators/{}/replication-info", pct(arn)),
            Some(body),
        )
        .await
}

/// Poll `DescribeReplicator` until it reports `state`, and hand that read back.
///
/// Waits for the CONDITION rather than for a span: the transition is one the clock
/// owes the replicator, so the loop looks again until the state is reported or
/// [`SETTLED_DEADLINE`] passes.
async fn poll_until_replicator_reports(
    emulator: &Emulator,
    arn: &str,
    state: &str,
    case: &str,
) -> Reply {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    loop {
        let described = describe_replicator(emulator, arn).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeReplicator to answer, got {} {}",
            described.status, described.body
        );
        if described.at("/replicatorState").as_str() == Some(state) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the replicator never reported {state}, last read {}",
            described.body
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}
