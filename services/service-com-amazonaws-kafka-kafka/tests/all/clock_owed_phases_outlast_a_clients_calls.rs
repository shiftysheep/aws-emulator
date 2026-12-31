// SPDX-License-Identifier: CC0-1.0

//! The transient phases of this service's resources, as the CLIENT that started
//! one sees them.
//!
//! RULE under test: a transition this service owes the clock is an OBSERVABLE phase
//! of the resource. The call that starts it answers the transient value, the record
//! carries that value until the instant the service STORED for the transition falls
//! due, every reader reports it from the record while it stands and the calls that
//! phase refuses are refused, and only the CLOCK reaching that instant materialises
//! the terminal value. A phase no caller can observe is a state machine with no
//! intermediate state, and every precondition that exists BECAUSE the resource is
//! still settling becomes unreachable.
//!
//! A client that has to read the phase across a whole SEQUENCE of its own calls
//! moves the stored instant ahead, which is the one thing that keeps the phase
//! observable however fast the host runs — and the span itself outlasts the round
//! trip of the client's next call, so a client that simply calls again reads the
//! phase too (`bring_up_spans_settle_on_the_next_read`).
//!
//! The rows span what the rule generalises over — WHICH transition is in flight —
//! a cluster's activation, the change an accepted cluster update applies, a topic's
//! activation, a topic's removal — and, for the cluster phases, which operation
//! starts the phase and which operations it refuses.
//!
//! Nothing here sleeps for a span and nothing asserts on elapsed time: each phase is
//! held open by the instant the service STORED, and every wait is a poll for the
//! condition with a deadline far above any span this service owes.

use std::time::Duration;

use serde_json::{json, Value};

use crate::kafka_harness::{
    assert_owed_past_the_clients_next_call, hold_until, pct, poll_until_active, ClusterRequest,
    Emulator, Owed, Reply, HELD_WINDOW,
};

/// RULE: every clock-owed transition of a bring-up stores the instant it comes due
/// AHEAD of the call that started it, and far enough ahead that the next call that
/// call's client makes still reads the transient value.
///
/// Read off the STORED instant (the harness's own [`owed_due`], the read
/// counterpart of its hold helper), so the row says nothing about how fast the host
/// runs: the bound is a floor two orders of magnitude under the span this service
/// owes.
#[tokio::test]
async fn every_clock_owed_instant_outlasts_the_clients_next_call() {
    let emulator = Emulator::new();

    // ROW 1 — a cluster's activation, owed from the create that minted it.
    let cluster = emulator
        .create_ok(&ClusterRequest::named("owed-instants"))
        .await;
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::ClusterActivation(&cluster),
        "a cluster's activation",
    );

    // ROW 2 — the change an accepted cluster UPDATE applies, owed from the update
    // that filed it: the operation the caller was handed is what it tracks, so the
    // cluster stays UPDATING long enough for that caller to see it.
    poll_until_active(&emulator, &cluster, "owed-instants").await;
    let version = emulator
        .describe(&cluster)
        .await
        .at("/clusterInfo/currentVersion")
        .as_str()
        .expect("an ACTIVE cluster reports a currentVersion")
        .to_string();
    let updated = emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/monitoring", pct(&cluster)),
            Some(json!({ "currentVersion": version, "enhancedMonitoring": "PER_BROKER" })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "case {:?}: expected UpdateMonitoring to be accepted, got {} {}",
        "a cluster update", updated.status, updated.body
    );
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::ClusterUpdate(&cluster),
        "a cluster update",
    );

    // ROW 3 — a topic's activation, owed from the create that filed it.
    poll_until_active(&emulator, &cluster, "owed-instants").await;
    let created = emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topics", pct(&cluster)),
            Some(json!({
                "topicName": "orders",
                "partitionCount": 1,
                "replicationFactor": 1,
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected CreateTopic to be accepted, got {} {}",
        "a topic's activation", created.status, created.body
    );
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::TopicActivation(&cluster, "orders"),
        "a topic's activation",
    );

    // ROW 4 — a topic's removal, owed from the delete that accepted it.
    let deleted = emulator
        .call(
            "DELETE",
            &format!("/v1/clusters/{}/topics/{}", pct(&cluster), pct("orders")),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {:?}: expected DeleteTopic to be accepted, got {} {}",
        "a topic's removal", deleted.status, deleted.body
    );
    assert_owed_past_the_clients_next_call(
        &emulator,
        Owed::TopicRemoval(&cluster, "orders"),
        "a topic's removal",
    );
}

/// RULE: the `CREATING` phase of a provisioned cluster is observable to the client
/// that created it — every read reports it, every operation AWS refuses in it is
/// refused with that operation's own sentence, a refused call leaves the record
/// alone, and the same calls are served once the cluster has settled.
///
/// The rows are the operations the phase refuses, each with the sentence Amazon MSK
/// answers it with.
///
/// The phase is held open by the instant the service STORED for it (the harness's
/// hold helper), so every call below is made inside it however fast the host runs,
/// and the transition is then made due so the next read ends the phase — the span
/// itself is pinned by `bring_up_spans_settle_on_the_next_read`.
#[tokio::test]
async fn a_creating_cluster_is_observable_until_it_settles() {
    let case = "a freshly created provisioned cluster";
    let emulator = Emulator::new();
    let arn = emulator
        .create_ok(&ClusterRequest::named("creating-phase"))
        .await;
    hold_until(&emulator, Owed::ClusterActivation(&arn), HELD_WINDOW);

    // The create's own answer, and the two readers, all report the phase.
    let described = emulator.describe(&arn).await;
    assert_eq!(
        described.at("/clusterInfo/state").as_str(),
        Some("CREATING"),
        "case {case:?}: DescribeCluster must report the phase the create left the cluster in, \
         got {}",
        described.body
    );
    let version = described
        .at("/clusterInfo/currentVersion")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeCluster reported no currentVersion"))
        .to_string();
    assert_eq!(
        emulator
            .describe_v2(&arn)
            .await
            .at("/clusterInfo/state")
            .as_str(),
        Some("CREATING"),
        "case {case:?}: DescribeClusterV2 must report the same phase"
    );
    let listed = emulator.list("").await;
    assert_eq!(
        listed.at("/clusterInfoList/0/state").as_str(),
        Some("CREATING"),
        "case {case:?}: the listing must report the same phase, got {}",
        listed.body
    );

    // The operations AWS refuses while a cluster has no brokers yet, each with its
    // own sentence. The two reads name the state the cluster is in; a call that
    // CHANGES the cluster names the set of states it is accepted from.
    let refused: &[(&str, &str, &str, Option<Value>, String)] = &[
        (
            "GetBootstrapBrokers",
            "GET",
            "/bootstrap-brokers",
            None,
            "You can't get bootstrap broker nodes for a cluster in CREATING state.".to_string(),
        ),
        (
            "ListNodes",
            "GET",
            "/nodes",
            None,
            "You can't list the nodes for a cluster that is in the CREATING state.".to_string(),
        ),
        (
            "RebootBroker",
            "PUT",
            "/reboot-broker",
            Some(json!({ "brokerIds": ["1"] })),
            ACTIVE_ONLY_REFUSAL.to_string(),
        ),
        (
            "UpdateMonitoring",
            "PUT",
            "/monitoring",
            Some(json!({ "currentVersion": version, "enhancedMonitoring": "PER_BROKER" })),
            ACTIVE_ONLY_REFUSAL.to_string(),
        ),
        (
            "DeleteCluster",
            "DELETE",
            "",
            None,
            "You can't delete cluster in CREATING state.".to_string(),
        ),
    ];
    for (operation, method, suffix, body, sentence) in refused {
        let reply = emulator
            .call(
                method,
                &format!("/v1/clusters/{}{suffix}", pct(&arn)),
                body.clone(),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code(), reply.error_message()),
            (400, "BadRequestException", sentence.as_str()),
            "case {operation:?} while CREATING: expected its own state refusal, got {} {}",
            reply.status,
            reply.body
        );
    }

    // And the refusals changed nothing: the record is the one the create left.
    let after = emulator.describe(&arn).await;
    assert_eq!(
        (
            after.at("/clusterInfo/state").as_str(),
            after.at("/clusterInfo/currentVersion").as_str(),
            after.at("/clusterInfo/numberOfBrokerNodes").as_i64(),
        ),
        (Some("CREATING"), Some(version.as_str()), Some(3)),
        "case {case:?}: a refused call must leave the state, the version and the broker count \
         alone, got {}",
        after.body
    );

    // Once the cluster has settled, the same calls are served: the phase ENDS.
    hold_until(&emulator, Owed::ClusterActivation(&arn), Duration::ZERO);
    poll_until_active(&emulator, &arn, case).await;
    let brokers = emulator.bootstrap_brokers(&arn).await;
    assert_eq!(
        brokers.status, 200,
        "case {case:?}: GetBootstrapBrokers must be served once the cluster is ACTIVE, got {} {}",
        brokers.status, brokers.body
    );
    let nodes = emulator
        .call("GET", &format!("/v1/clusters/{}/nodes", pct(&arn)), None)
        .await;
    assert_eq!(
        (
            nodes.status,
            nodes.at("/nodeInfoList").as_array().map(Vec::len)
        ),
        (200, Some(3)),
        "case {case:?}: ListNodes must report the cluster's brokers once it is ACTIVE, got {} {}",
        nodes.status,
        nodes.body
    );
}

/// RULE: an accepted cluster update is an ASYNCHRONOUS cluster operation —
/// whichever update started it. The 200 hands back a cluster operation and nothing
/// else (`{ClusterArn, ClusterOperationArn}` is the operation's whole output), so
/// the handle a caller is given is what it tracks: until the clock owes that
/// operation its completion the cluster reads `UPDATING` with the handle as its
/// `ActiveOperationArn` and the setting the update moves still at its old value,
/// the operation is listed under `OperationArn` reporting `UPDATE_IN_PROGRESS`,
/// and the calls that state refuses are refused; once it lands the cluster is
/// `ACTIVE` with the change applied and the operation reports `UPDATE_COMPLETE`.
///
/// The rows are the three updates whose whole answer IS that handle: a broker-type
/// change, a security change and a Kafka-version upgrade.
#[tokio::test]
async fn an_accepted_update_is_observable_until_its_operation_lands() {
    let emulator = Emulator::new();
    for row in update_rows() {
        let UpdateRow {
            case,
            kafka_version,
            method,
            suffix,
            change,
            applied_at,
            applied,
        } = row;
        let request = ClusterRequest {
            kafka_version,
            ..ClusterRequest::named(&format!("updating-{}", case.to_lowercase()))
        };
        let arn = emulator.create_ok(&request).await;
        let version = poll_until_active(&emulator, &arn, case).await;
        let before = emulator.describe(&arn).await;
        let before_applied = before
            .at(applied_at)
            .as_str()
            .unwrap_or_default()
            .to_string();

        let accepted = emulator
            .call(
                method,
                &format!("/v1/clusters/{}{suffix}", pct(&arn)),
                Some(change(&version)),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected the update to be accepted, got {} {}",
            accepted.status, accepted.body
        );
        let operation_arn = accepted.body["clusterOperationArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an accepted update must hand back a clusterOperationArn, got {}",
                    accepted.body
                )
            })
            .to_string();

        // The phase the accepted update filed is held open by the instant the
        // service stored for it, so every call below is made inside it.
        hold_until(&emulator, Owed::ClusterUpdate(&arn), HELD_WINDOW);

        // The phase, read the way the client that made the call reads it.
        let rolling = emulator.describe(&arn).await;
        assert_eq!(
            (
                rolling.at("/clusterInfo/state").as_str(),
                rolling.at("/clusterInfo/activeOperationArn").as_str(),
                rolling.at(applied_at).as_str(),
            ),
            (
                Some("UPDATING"),
                Some(operation_arn.as_str()),
                Some(before_applied.as_str()),
            ),
            "case {case:?}: the cluster must read UPDATING under the operation it filed, with \
             the change not applied yet (it lands as {applied:?}), got {}",
            rolling.body
        );
        let listed = emulator
            .call(
                "GET",
                &format!("/v1/clusters/{}/operations", pct(&arn)),
                None,
            )
            .await;
        assert_eq!(
            listed.at("/clusterOperationInfoList/0/operationArn").as_str(),
            Some(operation_arn.as_str()),
            "case {case:?}: the operation must be listed under operationArn, got {}",
            listed.body
        );
        let operation = describe_operation(&emulator, &operation_arn).await;
        assert_eq!(
            operation
                .at("/clusterOperationInfo/operationState")
                .as_str(),
            Some("UPDATE_IN_PROGRESS"),
            "case {case:?}: the operation the update answered must report that it is running, \
             got {}",
            operation.body
        );

        // The calls this phase refuses are refused, and refuse nothing else: a
        // cluster takes one change at a time, and a delete waits for the work it
        // has in flight.
        for (operation_name, refused_method, refused_suffix, body, sentence) in [
            (
                "DeleteCluster",
                "DELETE",
                "",
                None,
                "You can't delete cluster in UPDATING state.".to_string(),
            ),
            (
                "RebootBroker",
                "PUT",
                "/reboot-broker",
                Some(json!({ "brokerIds": ["1"] })),
                ACTIVE_ONLY_REFUSAL.to_string(),
            ),
        ] {
            let reply = emulator
                .call(
                    refused_method,
                    &format!("/v1/clusters/{}{refused_suffix}", pct(&arn)),
                    body,
                )
                .await;
            assert_eq!(
                (reply.status, reply.error_code(), reply.error_message()),
                (400, "BadRequestException", sentence.as_str()),
                "case {case:?}: expected {operation_name} to be refused while the cluster is \
                 UPDATING, got {} {}",
                reply.status,
                reply.body
            );
        }

        // And the CLOCK ends the phase, with nothing but the stored instant
        // deciding when: the change lands and the operation reports it finished.
        hold_until(&emulator, Owed::ClusterUpdate(&arn), Duration::ZERO);
        poll_until_active(&emulator, &arn, case).await;
        let after = emulator.describe(&arn).await;
        assert_eq!(
            (
                after.at(applied_at).as_str(),
                after.at("/clusterInfo/activeOperationArn").as_str(),
            ),
            (Some(applied), None),
            "case {case:?}: the landed operation must leave the change applied and no longer \
             be the cluster's active operation, got {}",
            after.body
        );
        let operation = describe_operation(&emulator, &operation_arn).await;
        assert_eq!(
            operation
                .at("/clusterOperationInfo/operationState")
                .as_str(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: the landed operation must report that it finished, got {}",
            operation.body
        );
        assert!(
            !operation.at("/clusterOperationInfo/endTime").is_null(),
            "case {case:?}: a finished operation reports when it ended, got {}",
            operation.body
        );
    }
}

/// One row of [`an_accepted_update_is_observable_until_its_operation_lands`]: the
/// update operation that starts the phase, the cluster it starts it on, the change
/// it carries, and the member that reads the change back once it has landed.
struct UpdateRow {
    case: &'static str,
    /// The Apache Kafka version the row's cluster is created at — the source of the
    /// upgrade row's ladder, and the default elsewhere.
    kafka_version: &'static str,
    method: &'static str,
    /// The path under `/v1/clusters/{ClusterArn}` the operation is bound to.
    suffix: &'static str,
    /// The request body, over the version the cluster will accept its next change
    /// from.
    change: fn(&str) -> Value,
    /// Where a reader reports the value this change moves.
    applied_at: &'static str,
    /// What that member must read once the operation has landed.
    applied: &'static str,
}

/// The three updates whose whole answer is the handle to a cluster operation.
fn update_rows() -> Vec<UpdateRow> {
    vec![
        UpdateRow {
            case: "UpdateBrokerType",
            kafka_version: "3.8.x",
            method: "PUT",
            suffix: "/nodes/type",
            change: |version| {
                json!({ "currentVersion": version, "targetInstanceType": "kafka.m5.xlarge" })
            },
            applied_at: "/clusterInfo/brokerNodeGroupInfo/instanceType",
            applied: "kafka.m5.xlarge",
        },
        UpdateRow {
            case: "UpdateSecurity",
            kafka_version: "3.8.x",
            method: "PATCH",
            suffix: "/security",
            change: |version| {
                json!({
                    "currentVersion": version,
                    "encryptionInfo": {
                        "encryptionInTransit": { "clientBroker": "TLS_PLAINTEXT" },
                    },
                })
            },
            applied_at: "/clusterInfo/encryptionInfo/encryptionInTransit/clientBroker",
            applied: "TLS_PLAINTEXT",
        },
        UpdateRow {
            case: "UpdateClusterKafkaVersion",
            kafka_version: "3.8.x",
            method: "PUT",
            suffix: "/version",
            // `3.9.x` is the one target `GetCompatibleKafkaVersions` publishes for a
            // `3.8.x` cluster: the next release of its own line.
            change: |version| {
                json!({ "currentVersion": version, "targetKafkaVersion": "3.9.x" })
            },
            applied_at: "/clusterInfo/currentBrokerSoftwareInfo/kafkaVersion",
            applied: "3.9.x",
        },
    ]
}

/// The sentence Amazon MSK answers a call that CHANGES a cluster which is not in a
/// state that call is accepted from. Fixed text end to end, including the space
/// before the colon, and spelled out here so this suite pins the wording rather
/// than echoing the implementation's own constant.
const ACTIVE_ONLY_REFUSAL: &str =
    "This operation is only valid for resources that are in one of the following states :[ACTIVE]";

/// `DescribeClusterOperation`: `GET /v1/operations/{ClusterOperationArn}`.
async fn describe_operation(emulator: &Emulator, operation_arn: &str) -> Reply {
    emulator
        .call("GET", &format!("/v1/operations/{}", pct(operation_arn)), None)
        .await
}

