// SPDX-License-Identifier: CC0-1.0

//! What it COSTS a client to walk this service's bring-up: create a cluster, create a
//! topic on it, then take both back down, reading each resource back the way a client
//! waiting on a lifecycle does.
//!
//! RULE under test: the instant this service owes a clock-owed transition is stored
//! AHEAD of the call that starts it — the announcing call answers the transient value,
//! the record carries it, and the next call the client makes with the identifier it was
//! just handed still reads it, so the phase and the refusals that go with it are
//! observable to a client that is not in this process — and the whole sequence still
//! settles on the calls that client makes rather than on the wall-clock budget its
//! session has left. A client waiting on a lifecycle looks again at an AWS-sized
//! cadence (seconds to tens of seconds), so every span of the sequence has to be long
//! enough to be seen at all and short enough that the spans it crosses together stay
//! far inside the deadline its waiter allows.
//!
//! The rows span what the rule generalises over: WHICH transition of the sequence is in
//! flight (a cluster's activation, a topic's activation, a topic's removal, the
//! cluster's own removal) and WHICH kind of cluster is brought up (a `CreateCluster`
//! provisioned one, a `CreateClusterV2` provisioned one, a `CreateClusterV2` serverless
//! one), since the bound belongs to every transition of the sequence rather than to any
//! one of them.
//!
//! Nothing here sleeps for a span or asserts on elapsed time. Each bound is read off the
//! instant the service STORED, against a floor two orders of magnitude under the span
//! this service owes, so the row says nothing about how fast the host runs; and each
//! transient value is read while the stored instant is HELD ahead, so the phase is
//! reported however fast the host runs.

use std::time::Duration;

use serde_json::json;

use service_com_amazonaws_kafka_kafka::state::{
    CLUSTER_ACTIVATION_DELAY, CLUSTER_DELETION_DELAY, TOPIC_ACTIVATION_DELAY, TOPIC_DELETION_DELAY,
};

use crate::kafka_harness::{
    assert_owed_past_the_clients_next_call, hold_until, pct, v2_provisioned_body, ClusterRequest,
    Emulator, Owed, Reply, CLUSTER_ACTIVE_DEADLINE, HELD_WINDOW,
};

/// The Apache Kafka version and broker type the v2 provisioned row asks for: the pair a
/// client of a standard provisioned cluster submits.
const KAFKA_VERSION: &str = "3.9.x";
const INSTANCE_TYPE: &str = "kafka.m5.large";

/// The shortest cadence a client waiting on an AWS lifecycle looks again at. AWS's own
/// waiters poll a cluster lifecycle every few seconds to every few tens of seconds, so a
/// span of several seconds is one such client reads the transient phase on its first
/// look again and the terminal value on its next.
const CLIENT_POLL_CADENCE: Duration = Duration::from_secs(5);

/// How one row stands its cluster up, and what the create answers with.
enum Kind {
    /// `CreateCluster`: `POST /v1/clusters`.
    V1Provisioned,
    /// `CreateClusterV2` with a `Provisioned` body.
    V2Provisioned,
    /// `CreateClusterV2` with a `Serverless` body, which provisions its own brokers.
    V2Serverless,
}

/// RULE: whichever call starts it, a cluster's activation is announced as `CREATING`,
/// the record carries that state while the stored instant is ahead, and the first read
/// taken once that instant is due reports `ACTIVE` — with the instant itself still ahead
/// of the client's next call.
#[tokio::test]
async fn every_cluster_kind_settles_on_the_next_read_a_client_takes() {
    let emulator = Emulator::new();
    for (case, name, kind) in [
        (
            "a provisioned cluster created by CreateCluster",
            "converge-v1-provisioned",
            Kind::V1Provisioned,
        ),
        (
            "a provisioned cluster created by CreateClusterV2",
            "converge-v2-provisioned",
            Kind::V2Provisioned,
        ),
        (
            "a serverless cluster created by CreateClusterV2",
            "converge-v2-serverless",
            Kind::V2Serverless,
        ),
    ] {
        let created = match kind {
            Kind::V1Provisioned => emulator.create(&ClusterRequest::named(name)).await,
            Kind::V2Provisioned => {
                emulator
                    .create_cluster_v2(v2_provisioned_body(name, KAFKA_VERSION, INSTANCE_TYPE))
                    .await
            }
            Kind::V2Serverless => {
                emulator
                    .create_cluster_v2(json!({
                        "clusterName": name,
                        "serverless": {
                            "vpcConfigs": [{ "subnetIds": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"] }],
                            "clientAuthentication": { "sasl": { "iam": { "enabled": true } } },
                        },
                    }))
                    .await
            }
        };
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be accepted, got {} {}",
            created.status, created.body
        );
        assert_eq!(
            created.at("/state").as_str(),
            Some("CREATING"),
            "case {case:?}: expected the create to answer the state it starts the cluster in, got \
             {}",
            created.body
        );
        let arn = created
            .at("/clusterArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no clusterArn"))
            .to_string();

        // The bound: the activation is still owed when the client's next call lands, so
        // that call reads the cluster still coming up.
        assert_owed_past_the_clients_next_call(&emulator, Owed::ClusterActivation(&arn), case);

        // The phase is still a phase: held ahead, the record reports it.
        hold_until(&emulator, Owed::ClusterActivation(&arn), HELD_WINDOW);
        assert_eq!(
            reported_state(&emulator, &arn).await,
            "CREATING",
            "case {case:?}: a cluster whose activation is still ahead must report CREATING"
        );

        // And once it is due, the FIRST read reports the terminal value.
        hold_until(&emulator, Owed::ClusterActivation(&arn), Duration::ZERO);
        assert_eq!(
            reported_state(&emulator, &arn).await,
            "ACTIVE",
            "case {case:?}: the first read taken once the activation is due must report ACTIVE"
        );
    }
}

/// RULE: the same bound for the three transitions the rest of the sequence crosses — a
/// topic's activation, the topic's removal and the cluster's own removal — each
/// announced as its transient value and terminal on the next read the client takes.
#[tokio::test]
async fn the_rest_of_the_sequence_settles_on_the_next_read_a_client_takes() {
    let case = "a topic created and taken down on a provisioned cluster";
    let topic = "orders";
    let emulator = Emulator::new();
    let arn = emulator
        .create_ok(&ClusterRequest::named("converge-sequence"))
        .await;
    hold_until(&emulator, Owed::ClusterActivation(&arn), Duration::ZERO);
    assert_eq!(
        reported_state(&emulator, &arn).await,
        "ACTIVE",
        "case {case:?}: the cluster must be ACTIVE before its topics are created"
    );

    // A topic's activation.
    let created = emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topics", pct(&arn)),
            Some(json!({
                "topicName": topic,
                "partitionCount": 1,
                "replicationFactor": 1,
            })),
        )
        .await;
    assert_eq!(
        (created.status, created.at("/status").as_str()),
        (200, Some("CREATING")),
        "case {case:?}: expected CreateTopic to answer the status it starts the topic in, got {} \
         {}",
        created.status,
        created.body
    );
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::TopicActivation(&arn, topic),
        "a topic's activation",
    );
    hold_until(&emulator, Owed::TopicActivation(&arn, topic), HELD_WINDOW);
    assert_eq!(
        reported_topic_status(&emulator, &arn, topic).await,
        "CREATING",
        "case {case:?}: a topic whose activation is still ahead must report CREATING"
    );
    hold_until(&emulator, Owed::TopicActivation(&arn, topic), Duration::ZERO);
    assert_eq!(
        reported_topic_status(&emulator, &arn, topic).await,
        "ACTIVE",
        "case {case:?}: the first read taken once the activation is due must report ACTIVE"
    );

    // The topic's removal.
    let deleted = emulator
        .call(
            "DELETE",
            &format!("/v1/clusters/{}/topics/{}", pct(&arn), pct(topic)),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected DeleteTopic to be accepted, got {} {}",
        deleted.status, deleted.body
    );
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::TopicRemoval(&arn, topic),
        "a topic's removal",
    );
    hold_until(&emulator, Owed::TopicRemoval(&arn, topic), HELD_WINDOW);
    assert_eq!(
        reported_topic_status(&emulator, &arn, topic).await,
        "DELETING",
        "case {case:?}: a topic whose removal is still ahead must report DELETING"
    );
    hold_until(&emulator, Owed::TopicRemoval(&arn, topic), Duration::ZERO);
    let gone = read_topic(&emulator, &arn, topic).await;
    assert_eq!(
        (gone.status, gone.error_code()),
        (404, "NotFoundException"),
        "case {case:?}: the first read taken once the removal is due must answer not-found, got \
         {} {}",
        gone.status,
        gone.body
    );

    // And the cluster's own removal.
    let deleted = emulator
        .call("DELETE", &format!("/v1/clusters/{}", pct(&arn)), None)
        .await;
    assert_eq!(
        (deleted.status, deleted.at("/state").as_str()),
        (200, Some("DELETING")),
        "case {case:?}: expected DeleteCluster to answer the state it leaves the cluster in, got \
         {} {}",
        deleted.status,
        deleted.body
    );
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::ClusterRemoval(&arn),
        "a cluster's removal",
    );
    hold_until(&emulator, Owed::ClusterRemoval(&arn), HELD_WINDOW);
    assert_eq!(
        reported_state(&emulator, &arn).await,
        "DELETING",
        "case {case:?}: a cluster whose removal is still ahead must report DELETING"
    );
    hold_until(&emulator, Owed::ClusterRemoval(&arn), Duration::ZERO);
    let gone = emulator.describe_v2(&arn).await;
    assert_eq!(
        (gone.status, gone.error_code()),
        (404, "NotFoundException"),
        "case {case:?}: the first read taken once the removal is due must answer not-found, got \
         {} {}",
        gone.status,
        gone.body
    );
}

/// RULE: the spans the WHOLE bring-up crosses are each observable to a client polling at
/// an AWS-sized cadence and together stay far inside the deadline that client's waiter
/// allows, so the sequence converges on the calls it makes rather than on its session's
/// wall-clock budget.
#[test]
fn the_spans_one_bring_up_crosses_are_each_seen_and_together_converge() {
    let crossed = [
        ("a cluster's activation", CLUSTER_ACTIVATION_DELAY),
        ("a topic's activation", TOPIC_ACTIVATION_DELAY),
        ("a topic's removal", TOPIC_DELETION_DELAY),
        ("a cluster's removal", CLUSTER_DELETION_DELAY),
    ];
    for (case, span) in crossed {
        assert!(
            span <= CLIENT_POLL_CADENCE,
            "case {case:?}: expected a span of at most one look again of a client polling at an \
             AWS-sized cadence ({CLIENT_POLL_CADENCE:?}), so that client reads the terminal value \
             on its next poll, got {span:?}"
        );
    }
    let total: Duration = crossed.iter().map(|(_, span)| *span).sum();
    assert!(
        total <= CLUSTER_ACTIVE_DEADLINE,
        "case {:?}: expected the spans one bring-up crosses to total far inside the \
         {CLUSTER_ACTIVE_DEADLINE:?} a client's waiter allows, so the sequence converges on the \
         calls it makes, got {total:?} over {crossed:?}",
        "the whole bring-up"
    );
}

/// The state `DescribeClusterV2` reports for `arn` — the reader that serves both cluster
/// kinds.
async fn reported_state(emulator: &Emulator, arn: &str) -> String {
    emulator
        .describe_v2(arn)
        .await
        .at("/clusterInfo/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// `DescribeTopic` for one topic of `cluster`.
async fn read_topic(emulator: &Emulator, cluster: &str, topic: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/topics/{}", pct(cluster), pct(topic)),
            None,
        )
        .await
}

/// The status `DescribeTopic` reports for one topic of `cluster`.
async fn reported_topic_status(emulator: &Emulator, cluster: &str, topic: &str) -> String {
    read_topic(emulator, cluster, topic)
        .await
        .at("/status")
        .as_str()
        .unwrap_or_default()
        .to_string()
}
