// SPDX-License-Identifier: CC0-1.0

//! What a CREATE answers a broker count outside the window the model bounds it by,
//! driven end to end over the same `MultiServiceRouter` the emulator serves from
//! (the shared `kafka_harness`).
//!
//! RULE under test: a provisioned cluster's brokers are spread evenly over the
//! Availability Zones its client subnets span, so the broker count is admitted
//! against that LAYOUT — and a count the layout cannot hold is refused with HTTP 400
//! `BadRequestException`, Amazon MSK's fixed Availability-Zone-multiple sentence as
//! the WHOLE message and `numberOfBrokerNodes` in `invalidParameter`, the
//! machine-readable half of that answer. A count below one broker is the count no
//! placement could hold whatever the request names, so it is answered from the
//! request alone; a count above the window's ceiling is answered once the placement
//! itself has been admitted. Neither is reported as a body the service could not
//! read, which names no member at all
//! (`refusal_wording.rs` owns that answer for the members the model's own walk
//! judges).
//!
//! The rows differ along what the rule generalises over: WHICH side of the window
//! the count falls (both published bounds, one past each of them, and far past them),
//! the OPERATION that carries it (`CreateCluster`'s own `NumberOfBrokerNodes` and
//! `CreateClusterV2`'s inside its `Provisioned` block, which the model bounds
//! identically) and, at the boundaries, the counts the window DOES admit — each of
//! which is created and read back through the cluster's own reader — and a body
//! carrying no count at all, which is no count outside the window but a body the
//! create could not read as its shape.
//!
//! The window is the model's: `CreateClusterRequest$NumberOfBrokerNodes` and
//! `ProvisionedRequest$NumberOfBrokerNodes` both target `__integerMin1Max15`
//! (`smithy_query(query="shape",shape="com.amazonaws.kafka#CreateClusterRequest,
//! com.amazonaws.kafka#ProvisionedRequest")` -> `range` min 1, max 15). Which refusal
//! each side earns is recorded behaviour, and the ORDER it is answered in relative to
//! the client subnets is driven with a real Amazon EC2 beside this service in
//! `core/router/tests/all/kafka_placement_subnets_resolve_in_ec2.rs`.

use serde_json::{json, Value};

use crate::kafka_harness::{v2_provisioned_body, ClusterRequest, Emulator, Reply};

/// The published bounds of that window, written out here rather than read from the
/// service, so a drift in its own constant fails this suite.
const BROKER_NODES_MIN: i64 = 1;
const BROKER_NODES_MAX: i64 = 15;

/// The whole sentence Amazon MSK refuses a broker count its layout cannot hold
/// with: fixed text end to end, including the illustrative two-zone clause, and
/// carrying neither the count asked for nor the number of zones found. Written out
/// here for the same reason.
const ZONE_MULTIPLE_MESSAGE: &str =
    "The target number of broker nodes must be a multiple of the number of Availability Zones in \
     the Client subnets parameter. For example, for a cluster with subnets in 2 Availability \
     Zones, the target number of brokers must be a multiple of 2.";

/// The member such a refusal names at fault, as the wire spells it.
const BROKER_COUNT_MEMBER: &str = "numberOfBrokerNodes";

/// The sentence this service answers a body it could not read as the operation's
/// shape with, which is what a body carrying NO count earns. Written out here for the
/// same reason as the others.
const INVALID_REQUEST_BODY_MESSAGE: &str = "Invalid request body";

/// The broker software and hardware every row asks for: both admitted, so a row
/// exercises its count rather than the rest of the body.
const KAFKA_VERSION: &str = "3.9.x";
const INSTANCE_TYPE: &str = "kafka.m5.large";

/// A `CreateCluster` body asking for `brokers` brokers under `name`.
fn v1_body(name: &str, brokers: i64) -> Value {
    ClusterRequest {
        brokers,
        kafka_version: KAFKA_VERSION,
        instance_type: INSTANCE_TYPE,
        ..ClusterRequest::named(name)
    }
    .to_json()
}

/// The same for `CreateClusterV2`, whose `Provisioned` block carries the member.
fn v2_body(name: &str, brokers: i64) -> Value {
    let mut body = v2_provisioned_body(name, KAFKA_VERSION, INSTANCE_TYPE);
    body["provisioned"]["numberOfBrokerNodes"] = json!(brokers);
    body
}

/// One create as the rows drive it: the operation's name, the URI the model binds it
/// to, and how it writes a broker count into its own body.
struct Create {
    operation: &'static str,
    uri: &'static str,
    body: fn(&str, i64) -> Value,
}

/// Both creates, which the model bounds the member identically on.
fn creates() -> Vec<Create> {
    vec![
        Create {
            operation: "CreateCluster",
            uri: "/v1/clusters",
            body: v1_body,
        },
        Create {
            operation: "CreateClusterV2",
            uri: "/api/v2/clusters",
            body: v2_body,
        },
    ]
}

/// Assert `reply` is the layout refusal, naming the member at fault and carrying no
/// value of the request.
fn assert_layout_refusal(reply: &Reply, case: &str, count: i64) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (400, "BadRequestException", ZONE_MULTIPLE_MESSAGE),
        "case {case:?}: expected 400 BadRequestException {ZONE_MULTIPLE_MESSAGE:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(BROKER_COUNT_MEMBER),
        "case {case:?}: expected the refusal to name {BROKER_COUNT_MEMBER:?} at fault, got {}",
        reply.body
    );
    assert!(
        !reply.error_message().contains(&count.to_string()),
        "case {case:?}: the sentence must carry no value of the request, got {:?}",
        reply.error_message()
    );
}

/// RULE: a broker count outside the window is refused about the member, in the one
/// sentence MSK states that rule in, on both sides of the window and on both creates.
#[tokio::test]
async fn a_broker_count_outside_the_window_is_refused_about_the_member() {
    let emulator = Emulator::new();

    // One past each published bound, far past each of them, and the count that asks
    // for no broker at all.
    let counts: [i64; 5] = [
        BROKER_NODES_MIN - 1,
        BROKER_NODES_MAX + 1,
        -7,
        0,
        BROKER_NODES_MAX * 7,
    ];
    for count in counts {
        for create in creates() {
            let case = format!("{}/numberOfBrokerNodes={count}", create.operation);
            let reply = emulator
                .call(
                    "POST",
                    create.uri,
                    Some((create.body)("broker-count-refused", count)),
                )
                .await;
            assert_layout_refusal(&reply, &case, count);
        }
    }

    // Not one of those creates registered a cluster: a refused create mints nothing.
    let listed = emulator.list("").await;
    assert_eq!(
        listed
            .at("/clusterInfoList")
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        0,
        "a refused create must register no cluster, got {}",
        listed.body
    );

    // The BOUNDARY below the rule: a body carrying NO count at all is not a count
    // outside the window but a body the create could not read as its shape, which the
    // modelled walk answers in this service's own sentence for that, naming no member
    // (`refusal_wording.rs` owns that class).
    for create in creates() {
        let case = format!("{}/numberOfBrokerNodes absent", create.operation);
        let mut body = (create.body)("broker-count-absent", 2);
        let block = match body.get("provisioned").is_some() {
            true => &mut body["provisioned"],
            false => &mut body,
        };
        let _ = block
            .as_object_mut()
            .expect("the create body is a JSON object")
            .remove(BROKER_COUNT_MEMBER);
        let reply = emulator.call("POST", create.uri, Some(body)).await;
        assert_eq!(
            (reply.status, reply.error_code(), reply.error_message()),
            (400, "BadRequestException", INVALID_REQUEST_BODY_MESSAGE),
            "case {case:?}: expected 400 BadRequestException {INVALID_REQUEST_BODY_MESSAGE:?}, \
             got {} {}",
            reply.status,
            reply.body
        );
        assert!(
            reply.at("/invalidParameter").is_null(),
            "case {case:?}: a body refusal names no member at fault, got {}",
            reply.body
        );
    }
}

/// RULE, at the boundary: the counts the window DOES admit are created and reported
/// back as the counts they are, so the rows above are answers about the window rather
/// than about the member.
#[tokio::test]
async fn a_broker_count_inside_the_window_is_created_and_read_back() {
    let emulator = Emulator::new();

    for count in [BROKER_NODES_MIN, BROKER_NODES_MAX] {
        // The count is created through each operation in turn, under its own name.
        for create in creates() {
            let case = format!("{}/numberOfBrokerNodes={count}", create.operation);
            let name = format!(
                "broker-count-{}-{count}",
                create.operation.to_lowercase()
            );
            let created = emulator
                .call("POST", create.uri, Some((create.body)(&name, count)))
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected the create to be accepted, got {} {}",
                created.status, created.body
            );
            let arn = created
                .at("/clusterArn")
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {}", created.body))
                .to_string();
            let described = emulator.describe(&arn).await;
            assert_eq!(
                described.at("/clusterInfo/numberOfBrokerNodes").as_i64(),
                Some(count),
                "case {case:?}: expected the cluster to report the count it was created with, \
                 got {}",
                described.body
            );
        }
    }
}
