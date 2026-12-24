// SPDX-License-Identifier: CC0-1.0

//! Which member a `CreateCluster` that is wrong in SEVERAL places is answered about.
//!
//! RULE under test: a provisioned create's BROKER NODE GROUP is admitted before the broker
//! software and hardware it asks to run on it, so a request whose group is unusable is
//! refused about `brokerNodeGroupInfo` even when the `kafkaVersion` or the `instanceType`
//! beside it is one the service does not offer either; a request whose group is admitted is
//! then refused about the version or the type.
//!
//! The rows differ along what the rule generalises over: WHICH of the two later members is
//! also wrong (the version, the broker type, both at once), and the boundary where the group
//! is fine, so the order is a fact of the handler rather than of one request. The refusals
//! are the service's own classes: HTTP 400 `BadRequestException` naming the member at fault
//! in `invalidParameter`.

use serde_json::Value;

use super::kafka_harness::{ClusterRequest, Emulator, Reply};

/// The sentence Amazon MSK answers a list naming the same item twice with: entirely fixed
/// text, carrying neither the repeated value nor the member that held it. Written out here
/// rather than read from the crate, so the wording is pinned by the suite.
const DUPLICATE_LIST_ITEMS: &str = "The list provided contains duplicate items.";

/// The member a refusal about the broker node group names at fault — the structure the
/// request carries its placement in, not the list inside it.
const BROKER_NODE_GROUP: &str = "brokerNodeGroupInfo";

/// A Kafka version outside every line the service offers a new cluster of, in the `X.Y.Z`
/// shape the catalog publishes its releases in.
const UNOFFERED_VERSION: &str = "9.9.9";

/// A broker type outside the published catalogue.
const UNCATALOGUED_INSTANCE_TYPE: &str = "kafka.nonesuch.large";

/// The subnet list a row uses when its placement is the DEFECT: one subnet named twice,
/// which names no second Availability Zone.
const REPEATED_SUBNETS: [&str; 2] = ["subnet-a", "subnet-a"];

/// The subnet list a row uses when its placement is FINE: three distinct subnets.
const DISTINCT_SUBNETS: [&str; 3] = ["subnet-a", "subnet-b", "subnet-c"];

/// What a row expects of the refusal: the member named at fault, and the test the message
/// is held to.
struct Expected {
    /// The `invalidParameter` the refusal must carry.
    parameter: &'static str,
    /// The message the refusal must carry in full, for a class whose sentence is fixed
    /// text, and `None` for one whose sentence names the catalog it offers instead
    /// (asserted by its fixed opening below).
    message: Option<&'static str>,
    /// The fixed opening of that catalog-naming sentence, for the rows above that carry no
    /// whole message.
    opens_with: Option<&'static str>,
}

/// One row: what it exercises, the request it submits, and the refusal it must earn.
struct Row {
    case: &'static str,
    request: ClusterRequest,
    expected: Expected,
}

/// The refusal a row earns, read off the wire.
fn assert_refused(reply: &Reply, case: &str, expected: &Expected) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "BadRequestException"),
        "case {case:?}: expected a 400 BadRequestException, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(expected.parameter),
        "case {case:?}: expected the refusal to name {} at fault, got {}",
        expected.parameter,
        reply.body
    );
    if let Some(message) = expected.message {
        assert_eq!(
            reply.error_message(),
            message,
            "case {case:?}: expected the message {message:?}, got {}",
            reply.body
        );
    }
    if let Some(opening) = expected.opens_with {
        assert!(
            reply.error_message().starts_with(opening),
            "case {case:?}: expected a message opening {opening:?}, got {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn the_broker_node_group_is_admitted_before_the_software_it_would_run() {
    let emulator = Emulator::new();

    let rows = vec![
        Row {
            case: "a repeated subnet beside a version the service does not offer",
            request: ClusterRequest {
                kafka_version: UNOFFERED_VERSION,
                subnets: REPEATED_SUBNETS.to_vec(),
                brokers: 2,
                ..ClusterRequest::named("precedence-group-and-version")
            },
            expected: Expected {
                parameter: BROKER_NODE_GROUP,
                message: Some(DUPLICATE_LIST_ITEMS),
                opens_with: None,
            },
        },
        Row {
            case: "a repeated subnet beside a broker type the catalogue does not carry",
            request: ClusterRequest {
                instance_type: UNCATALOGUED_INSTANCE_TYPE,
                subnets: REPEATED_SUBNETS.to_vec(),
                brokers: 2,
                ..ClusterRequest::named("precedence-group-and-type")
            },
            expected: Expected {
                parameter: BROKER_NODE_GROUP,
                message: Some(DUPLICATE_LIST_ITEMS),
                opens_with: None,
            },
        },
        Row {
            case: "a repeated subnet beside both of them",
            request: ClusterRequest {
                kafka_version: UNOFFERED_VERSION,
                instance_type: UNCATALOGUED_INSTANCE_TYPE,
                subnets: REPEATED_SUBNETS.to_vec(),
                brokers: 2,
                ..ClusterRequest::named("precedence-group-and-both")
            },
            expected: Expected {
                parameter: BROKER_NODE_GROUP,
                message: Some(DUPLICATE_LIST_ITEMS),
                opens_with: None,
            },
        },
        // The boundary of the same rule: with the group admitted, the version and the type
        // are what the create is answered about.
        Row {
            case: "a usable placement beside a version the service does not offer",
            request: ClusterRequest {
                kafka_version: UNOFFERED_VERSION,
                subnets: DISTINCT_SUBNETS.to_vec(),
                brokers: 3,
                ..ClusterRequest::named("precedence-version-alone")
            },
            expected: Expected {
                parameter: "kafkaVersion",
                message: None,
                opens_with: Some("Standard instance types are not supported for Kafka version"),
            },
        },
        Row {
            case: "a usable placement beside a broker type the catalogue does not carry",
            request: ClusterRequest {
                instance_type: UNCATALOGUED_INSTANCE_TYPE,
                subnets: DISTINCT_SUBNETS.to_vec(),
                brokers: 3,
                ..ClusterRequest::named("precedence-type-alone")
            },
            expected: Expected {
                parameter: "instanceType",
                message: None,
                opens_with: Some("Unsupported InstanceType specified. Valid values: ["),
            },
        },
    ];

    for row in &rows {
        let reply = emulator.create(&row.request).await;
        assert_refused(&reply, row.case, &row.expected);
    }

    // Not one of those creates registered a cluster: a refused create mints nothing.
    let listed = emulator.call("GET", "/v1/clusters", None).await;
    assert_eq!(
        listed.status, 200,
        "expected the listing to be served, got {} {}",
        listed.status, listed.body
    );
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
    assert_eq!(
        listed.at("/nextToken"),
        &Value::Null,
        "an empty listing carries no page cursor, got {}",
        listed.body
    );
}
