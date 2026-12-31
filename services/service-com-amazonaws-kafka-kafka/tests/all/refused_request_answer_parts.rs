// SPDX-License-Identifier: CC0-1.0

//! WHICH of its fixed sentences Amazon MSK answers a request it refuses with, and which
//! member it blames, driven end to end over the same `MultiServiceRouter` the emulator
//! serves from (the shared `kafka_harness`).
//!
//! Three rules, each asserted over a table rather than over one request:
//!
//! 1. The sentence a refused VALUE reads follows WHERE the request carried it. A value in
//!    the request BODY is read against the shape the operation declares, so a body
//!    breaking one of the model's own rules — a value outside an enum's value set, a
//!    string past a `length` bound or outside a `pattern`, a number outside a `range`, an
//!    absent required member — is a body the service could not read as that shape, and it
//!    reports the BODY ([`INVALID_REQUEST_BODY`]) rather than describing the value. A
//!    value carried OUTSIDE the body, in the query string, is read by the service itself
//!    and earns its generic parameter sentence ([`PARAMETERS_NOT_VALID`]). Neither names
//!    the member, the bound it broke or the value submitted.
//! 2. A CREATE brings a cluster up on one network type, so a body NAMING another — the
//!    other value the model's `NetworkType` names, or either of them in another case — is
//!    refused with the sentence that states that rule ([`CREATE_NETWORK_TYPE`]), naming
//!    `networkType` in `invalidParameter`, while a value that names no network type of
//!    this service at all is a body the create could not read as its shape and falls to
//!    rule 1 ([`INVALID_REQUEST_BODY`], naming no member). Both creates carry the same
//!    `ConnectivityInfo`, so both answer it that way;
//!    `UpdateConnectivity` is what moves a cluster to the other network type, which
//!    the last step of that test drives end to end.
//! 3. A SELECTION pattern — every member the model documents as "a list of regular
//!    expression patterns" — must be one the service can select names by: the empty
//!    string selects no name, a pattern past the longest the service reads
//!    ([`MAX_SELECTION_PATTERN_LENGTH`]) is past it, and text the regex compiler will not
//!    read is no pattern. All three read the service's one sentence for that
//!    ([`invalid_regex_message`]), whose only variable part is the offending pattern, with
//!    the member at fault in `invalidParameter`. The rule is the same for a flow's topics
//!    and for its consumer groups, on the create and on the update alike.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::invalid_regex_message;

use crate::kafka_harness::{pct, poll_until_active, ClusterRequest, Emulator, ACCOUNT, REGION};
use crate::refusal_wording::{INVALID_REQUEST_BODY, PARAMETERS_NOT_VALID};

/// The sentence MSK refuses a create whose network type it does not bring a cluster up
/// on with. Written out here rather than imported, so an assertion cannot agree with a
/// constant that is wrong.
const CREATE_NETWORK_TYPE: &str = "Invalid NetworkType value in ConnectivityInfo. When creating \
                                   a cluster, only IPV4 is supported.";

/// The longest a selection pattern may be, from the `length` the model puts on a
/// topic-selection pattern (`TopicsToReplicate` / `TopicsToExclude` target
/// `__listOf__stringMax249`). Written out for the same reason.
const MAX_SELECTION_PATTERN_LENGTH: usize = 249;

/// The modelled bound on a consumer-group selection pattern
/// (`ConsumerGroupsToReplicate` / `ConsumerGroupsToExclude` target
/// `__listOf__stringMax256`), which is LOOSER than the length the service reads — so a
/// pattern between the two is admitted off the wire and refused by rule 3.
const MAX_CONSUMER_GROUP_PATTERN_LENGTH: usize = 256;

/// The service-execution role a `CreateReplicator` request passes: a role of the
/// caller's own account, so the pass-role decision admits it and the rule under test is
/// what answers.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/MskReplicatorRole";

/// The identifier form this service appends to a resource name in an ARN.
const ISSUED_IDENTIFIER: &str = "11111111-2222-4333-8444-555555555555-1";

/// A `CurrentVersion` of the shape this service mints, so a request quoting one is
/// answered about its body rather than about the member's own form.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// A well-formed ARN of this account naming `resource`.
fn kafka_arn(resource: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:{resource}")
}

/// A `CreateChannel` body whose every other member is one the service reads, so a row
/// that edits ONE member exercises that member alone.
fn channel_body(name: &str, value_converter: &str, storage_class: &str) -> Value {
    json!({
        "channelName": name,
        "topicConfigurationList": [{
            "topicArn": kafka_arn("topic/orders"),
            "recordConverter": { "valueConverter": value_converter },
        }],
        "s3DestinationConfiguration": {
            "serviceExecutionRoleArn": ROLE_ARN,
            "deadLetterQueueS3": { "bucketArn": "arn:aws:s3:::channel-dead-letters" },
            "storage": {
                "bucketArn": "arn:aws:s3:::channel-records",
                "compressionType": "GZIP",
                "storageClass": storage_class,
            },
        },
    })
}

/// The two Kafka clusters a `CreateReplicator` row names, as the list entries carry
/// them. The clusters need not exist: every rule under test is decided on the REQUEST,
/// before anything it names is resolved.
fn kafka_clusters() -> Value {
    json!([
        {
            "amazonMskCluster": { "mskClusterArn": kafka_arn(&format!("cluster/selection-source/{ISSUED_IDENTIFIER}")) },
            "vpcConfig": { "subnetIds": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"] },
        },
        {
            "amazonMskCluster": { "mskClusterArn": kafka_arn(&format!("cluster/selection-target/{ISSUED_IDENTIFIER}")) },
            "vpcConfig": { "subnetIds": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"] },
        },
    ])
}

/// A `CreateReplicator` body whose flow carries `topics` and `groups` as its selection
/// lists, and whose every other member is one the service reads.
fn replicator_body(name: &str, topics: Value, groups: Value) -> Value {
    json!({
        "replicatorName": name,
        "serviceExecutionRoleArn": ROLE_ARN,
        "kafkaClusters": kafka_clusters(),
        "replicationInfoList": [{
            "sourceKafkaClusterArn": kafka_arn(&format!("cluster/selection-source/{ISSUED_IDENTIFIER}")),
            "targetKafkaClusterArn": kafka_arn(&format!("cluster/selection-target/{ISSUED_IDENTIFIER}")),
            "targetCompressionType": "NONE",
            "topicReplication": topics,
            "consumerGroupReplication": groups,
        }],
    })
}

/// An `UpdateReplicationInfo` body carrying `topics` and `groups`, addressed at a
/// replicator ARN this endpoint resolves nothing under: every rule under test is decided
/// on the REQUEST, before that ARN is resolved, so a row that reads the version refusal
/// instead is a row whose body was ADMITTED.
fn update_body(topics: Option<Value>, groups: Option<Value>) -> Value {
    let mut body = json!({
        "currentVersion": VERSION_TOKEN,
        "sourceKafkaClusterArn": kafka_arn(&format!("cluster/selection-source/{ISSUED_IDENTIFIER}")),
        "targetKafkaClusterArn": kafka_arn(&format!("cluster/selection-target/{ISSUED_IDENTIFIER}")),
    });
    if let Some(topics) = topics {
        body["topicReplication"] = topics;
    }
    if let Some(groups) = groups {
        body["consumerGroupReplication"] = groups;
    }
    body
}

/// The URI of `UpdateReplicationInfo` for a replicator this endpoint never minted.
fn update_uri() -> String {
    format!(
        "/replication/v1/replicators/{}/replication-info",
        pct(&kafka_arn(&format!(
            "replicator/never-minted/{ISSUED_IDENTIFIER}"
        )))
    )
}

/// A `TopicReplication` update whose every required member is present, carrying
/// `to_replicate` and `to_exclude`.
fn topic_update(to_replicate: Value, to_exclude: Value) -> Value {
    json!({
        "topicsToReplicate": to_replicate,
        "topicsToExclude": to_exclude,
        "detectAndCopyNewTopics": true,
        "copyTopicConfigurations": true,
        "copyAccessControlListsForTopics": false,
    })
}

/// A `ConsumerGroupReplication` update whose every required member is present, carrying
/// `to_replicate` and `to_exclude`.
fn consumer_group_update(to_replicate: Value, to_exclude: Value) -> Value {
    json!({
        "consumerGroupsToReplicate": to_replicate,
        "consumerGroupsToExclude": to_exclude,
        "detectAndCopyNewConsumerGroups": true,
        "synchroniseConsumerGroupOffsets": true,
    })
}

/// One row of rule 1's table: the request to make, the sentence its refusal must carry,
/// and the values that sentence must state nothing of.
struct Refused {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    expected: &'static str,
    /// The member names and submitted values a sentence composed from the request
    /// would have leaked.
    withheld: Vec<String>,
}

/// RULE 1: the sentence a refused value reads follows WHERE the request carried it — the
/// invalid-body sentence for a value in the body, whatever rule of the model it broke,
/// and the generic parameter sentence for one in the query string — and neither names the
/// member, the bound or the value.
#[tokio::test]
async fn the_sentence_a_refused_value_reads_follows_where_the_request_carried_it() {
    let emulator = Emulator::new();
    let cluster = kafka_arn(&format!("cluster/never-minted/{ISSUED_IDENTIFIER}"));

    // The body rows span the violation classes the model can produce, over
    // nested enums, element lengths, patterns and absent required members; the
    // query-string rows span the two bounds `MaxResults` declares and three listings
    // that bind it, one of them cluster-scoped.
    let long_group = "g".repeat(MAX_CONSUMER_GROUP_PATTERN_LENGTH + 1);
    let long_topic = "t".repeat(MAX_SELECTION_PATTERN_LENGTH + 1);
    let long_name = "r".repeat(129);
    let rows: Vec<Refused> = vec![
        Refused {
            case: "CreateChannel: a valueConverter outside the modelled enum",
            method: "POST",
            uri: format!("/v1/clusters/{}/channels", pct(&cluster)),
            body: Some(channel_body("enum-converter", "YAML", "STANDARD")),
            expected: INVALID_REQUEST_BODY,
            withheld: vec!["YAML".to_string(), "valueConverter".to_string()],
        },
        Refused {
            case: "CreateChannel: a storageClass outside the modelled enum",
            method: "POST",
            uri: format!("/v1/clusters/{}/channels", pct(&cluster)),
            body: Some(channel_body("enum-storage", "JSON", "DEEP_ARCHIVE")),
            expected: INVALID_REQUEST_BODY,
            withheld: vec!["DEEP_ARCHIVE".to_string(), "storageClass".to_string()],
        },
        Refused {
            case: "CreateReplicator: a replicatorName past the modelled length",
            method: "POST",
            uri: "/replication/v1/replicators".to_string(),
            body: Some(replicator_body(
                &long_name,
                json!({ "topicsToReplicate": [".*"] }),
                json!({ "consumerGroupsToReplicate": [".*"] }),
            )),
            expected: INVALID_REQUEST_BODY,
            withheld: vec![long_name.clone(), "replicatorName".to_string()],
        },
        Refused {
            case: "CreateReplicator: a replicatorName outside the modelled pattern",
            method: "POST",
            uri: "/replication/v1/replicators".to_string(),
            body: Some(replicator_body(
                "-leading-hyphen",
                json!({ "topicsToReplicate": [".*"] }),
                json!({ "consumerGroupsToReplicate": [".*"] }),
            )),
            expected: INVALID_REQUEST_BODY,
            withheld: vec!["-leading-hyphen".to_string(), "replicatorName".to_string()],
        },
        Refused {
            case: "CreateReplicator: a consumer group pattern past the modelled length",
            method: "POST",
            uri: "/replication/v1/replicators".to_string(),
            body: Some(replicator_body(
                "group-too-long",
                json!({ "topicsToReplicate": [".*"] }),
                json!({
                    "consumerGroupsToReplicate": [".*"],
                    "consumerGroupsToExclude": [long_group.clone()],
                }),
            )),
            expected: INVALID_REQUEST_BODY,
            withheld: vec![long_group.clone(), "consumerGroupsToExclude".to_string()],
        },
        Refused {
            case: "CreateReplicator: no serviceExecutionRoleArn at all",
            method: "POST",
            uri: "/replication/v1/replicators".to_string(),
            body: Some(json!({
                "replicatorName": "no-role",
                "kafkaClusters": kafka_clusters(),
                "replicationInfoList": [],
            })),
            expected: INVALID_REQUEST_BODY,
            withheld: vec!["serviceExecutionRoleArn".to_string()],
        },
        Refused {
            case: "UpdateReplicationInfo: a topic pattern past the modelled length",
            method: "PUT",
            uri: update_uri(),
            body: Some(update_body(
                Some(topic_update(json!([".*"]), json!([long_topic.clone()]))),
                None,
            )),
            expected: INVALID_REQUEST_BODY,
            withheld: vec![long_topic.clone(), "topicsToExclude".to_string()],
        },
        Refused {
            case: "ListNodes: maxResults above the modelled maximum",
            method: "GET",
            uri: format!("/v1/clusters/{}/nodes?maxResults=101", pct(&cluster)),
            body: None,
            expected: PARAMETERS_NOT_VALID,
            withheld: vec!["101".to_string(), "maxResults".to_string()],
        },
        Refused {
            case: "ListReplicators: maxResults below the modelled minimum",
            method: "GET",
            uri: "/replication/v1/replicators?maxResults=0".to_string(),
            body: None,
            expected: PARAMETERS_NOT_VALID,
            withheld: vec!["maxResults".to_string()],
        },
        Refused {
            // A member a LIST of this service binds to the query string, carried here in
            // a CREATE's body as the required enum it is: the refusal names the member
            // alone, so what decides the sentence is the binding a value can be refused
            // at — this one.
            case: "CreateAssessment: an assessmentType outside its enum",
            method: "POST",
            uri: format!("/v1/clusters/{}/assessments", pct(&cluster)),
            body: Some(json!({ "assessmentType": "NOT_A_MODELLED_TYPE" })),
            expected: INVALID_REQUEST_BODY,
            withheld: vec![
                "assessmentType".to_string(),
                "NOT_A_MODELLED_TYPE".to_string(),
            ],
        },
        Refused {
            // Another listing of the same query member, on a CLUSTER-scoped surface, so
            // the row is about where the value travelled rather than about one listing.
            // `ListAssessmentFindings` is not a row here: that listing reads its page
            // size itself, after the resources its URI addresses have resolved
            // (`cluster_scoped_refusal_classes`), so rule 1 does not govern it.
            case: "ListAssessments: maxResults above the modelled maximum",
            method: "GET",
            uri: format!("/v1/clusters/{}/assessments?maxResults=101", pct(&cluster)),
            body: None,
            expected: PARAMETERS_NOT_VALID,
            withheld: vec!["101".to_string(), "maxResults".to_string()],
        },
    ];

    for row in &rows {
        let case = row.case;
        let expected = row.expected;
        let reply = emulator.call(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            (reply.status, reply.error_code(), reply.error_message()),
            (400, "BadRequestException", expected),
            "case {case}: expected 400 BadRequestException {expected:?}, got {} {}",
            reply.status,
            reply.body
        );
        for value in &row.withheld {
            assert!(
                !reply.error_message().contains(value.as_str()),
                "case {case}: the sentence must not state {value:?}, got {:?}",
                reply.error_message()
            );
        }
    }
}

/// RULE 2: both creates refuse a network type they do not bring a cluster up on, naming
/// `networkType` and stating the one they do — while a value naming no network type of
/// this service is answered as the body it could not be read as — and the network type a
/// create refuses is reached by UPDATING the cluster, which the last step drives end to
/// end.
#[tokio::test]
async fn a_create_refuses_a_network_type_it_does_not_bring_a_cluster_up_on() {
    let emulator = Emulator::new();

    // The values a row asks for, with the answer each earns: the other member of the
    // modelled enum and both members in another case NAME a network type, so they read
    // the create's own sentence and name the member; a token the service knows as no
    // network type, and the empty string, name none, so the body is what could not be
    // read. The enum's value set is
    // `service_com_amazonaws_kafka_kafka::ops::types::NETWORK_TYPE_VALUES`
    // (`smithy_query(query="shape",shape="com.amazonaws.kafka#NetworkType")` -> [IPV4,
    // DUAL]).
    let refused_types: [(&str, &str, Option<&str>); 5] = [
        ("DUAL", CREATE_NETWORK_TYPE, Some("networkType")),
        ("dual", CREATE_NETWORK_TYPE, Some("networkType")),
        ("ipv4", CREATE_NETWORK_TYPE, Some("networkType")),
        ("IPV6", INVALID_REQUEST_BODY, None),
        ("", INVALID_REQUEST_BODY, None),
    ];
    for (network_type, expected, parameter) in refused_types {
        // The v1 create, and the v2 create's provisioned body: the same
        // `BrokerNodeGroupInfo$ConnectivityInfo` travels at two depths.
        let v1 = json!({
            "clusterName": "network-type-v1",
            "kafkaVersion": "3.9.x",
            "numberOfBrokerNodes": 3,
            "brokerNodeGroupInfo": {
                "instanceType": "kafka.m5.large",
                "clientSubnets": ["subnet-a", "subnet-b", "subnet-c"],
                "connectivityInfo": { "networkType": network_type },
            },
        });
        let v2 = json!({
            "clusterName": "network-type-v2",
            "provisioned": {
                "kafkaVersion": "3.9.x",
                "numberOfBrokerNodes": 3,
                "brokerNodeGroupInfo": {
                    "instanceType": "kafka.m5.large",
                    "clientSubnets": ["subnet-a", "subnet-b", "subnet-c"],
                    "connectivityInfo": { "networkType": network_type },
                },
            },
        });
        for (operation, uri, body) in [
            ("CreateCluster", "/v1/clusters", v1),
            ("CreateClusterV2", "/api/v2/clusters", v2),
        ] {
            let case = format!("{operation}/networkType={network_type:?}");
            let reply = emulator.call("POST", uri, Some(body)).await;
            assert_eq!(
                (reply.status, reply.error_code(), reply.error_message()),
                (400, "BadRequestException", expected),
                "case {case}: expected 400 BadRequestException {expected:?}, got {} {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.at("/invalidParameter").as_str(),
                parameter,
                "case {case}: expected the refusal to name {parameter:?} at fault, got {}",
                reply.body
            );
        }
    }

    // CONTROL: the refused creates registered nothing, and the network type a create DOES
    // bring a cluster up on is served — named, and left out for the member's documented
    // default.
    assert!(
        emulator
            .list("")
            .await
            .at("/clusterInfoList")
            .as_array()
            .is_some_and(Vec::is_empty),
        "the refused creates must register no cluster"
    );
    let named = emulator
        .create_ok(&ClusterRequest {
            network_type: Some("IPV4"),
            ..ClusterRequest::named("network-type-ipv4")
        })
        .await;
    let defaulted = emulator
        .create_ok(&ClusterRequest::named("network-type-default"))
        .await;
    let version = poll_until_active(&emulator, &named, "the IPV4 cluster").await;
    poll_until_active(&emulator, &defaulted, "the defaulted cluster").await;

    // And the other network type is reached by UPDATING the cluster, so what rule 2
    // refuses is the CREATE rather than the value: the update is accepted and the
    // cluster's own reader reports the new network type once the clock has made it due.
    let updated = emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/connectivity", pct(&named)),
            Some(json!({
                "currentVersion": version,
                "connectivityInfo": { "networkType": "DUAL" },
            })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "expected UpdateConnectivity to be accepted, got {} {}",
        updated.status, updated.body
    );
    poll_until_active(&emulator, &named, "the accepted connectivity update").await;
    let described = emulator.describe(&named).await;
    assert_eq!(
        described.at("/clusterInfo/brokerNodeGroupInfo/connectivityInfo/networkType"),
        &json!("DUAL"),
        "expected the updated network type to read back, got {}",
        described.body
    );
}

/// RULE 3: a selection pattern the service cannot select names by is refused in the one
/// sentence for that, naming the member it came in — for a flow's topics and for its
/// consumer groups, on the create and on the update alike.
#[tokio::test]
async fn a_selection_pattern_must_be_one_the_service_can_select_names_by() {
    let emulator = Emulator::new();

    // The patterns a row submits: the empty string, one character past the longest the
    // service reads (which only a CONSUMER-GROUP member carries that far, the model's own
    // bound on a topic pattern being that same length — rule 1's table owns that row),
    // and two the regex compiler will not read.
    let too_long = "g".repeat(MAX_SELECTION_PATTERN_LENGTH + 1);
    let patterns: Vec<(&str, String, bool)> = vec![
        ("the empty pattern", String::new(), true),
        (
            "one character past the readable length",
            too_long.clone(),
            false,
        ),
        ("an unclosed group", "(orders".to_string(), true),
        ("an unclosed character class", "orders[".to_string(), true),
    ];

    for (pattern_case, pattern, every_member_carries_it) in &patterns {
        // Each member documented as a list of selection patterns, on both operations
        // that admit one, as `(case, method, uri, body, the member at fault)`.
        let rows: Vec<(&str, &str, String, Value, &str)> = vec![
            (
                "CreateReplicator/topicsToReplicate",
                "POST",
                "/replication/v1/replicators".to_string(),
                replicator_body(
                    "selection-topics-replicate",
                    json!({ "topicsToReplicate": [pattern] }),
                    json!({ "consumerGroupsToReplicate": [".*"] }),
                ),
                "topicsToReplicate",
            ),
            (
                "CreateReplicator/topicsToExclude",
                "POST",
                "/replication/v1/replicators".to_string(),
                replicator_body(
                    "selection-topics-exclude",
                    json!({ "topicsToReplicate": [".*"], "topicsToExclude": [pattern] }),
                    json!({ "consumerGroupsToReplicate": [".*"] }),
                ),
                "topicsToExclude",
            ),
            (
                "CreateReplicator/consumerGroupsToReplicate",
                "POST",
                "/replication/v1/replicators".to_string(),
                replicator_body(
                    "selection-groups-replicate",
                    json!({ "topicsToReplicate": [".*"] }),
                    json!({ "consumerGroupsToReplicate": [pattern] }),
                ),
                "consumerGroupsToReplicate",
            ),
            (
                "CreateReplicator/consumerGroupsToExclude",
                "POST",
                "/replication/v1/replicators".to_string(),
                replicator_body(
                    "selection-groups-exclude",
                    json!({ "topicsToReplicate": [".*"] }),
                    json!({
                        "consumerGroupsToReplicate": [".*"],
                        "consumerGroupsToExclude": [pattern],
                    }),
                ),
                "consumerGroupsToExclude",
            ),
            (
                "UpdateReplicationInfo/topicsToExclude",
                "PUT",
                update_uri(),
                update_body(
                    Some(topic_update(json!([".*"]), json!([pattern]))),
                    None,
                ),
                "topicsToExclude",
            ),
            (
                "UpdateReplicationInfo/consumerGroupsToExclude",
                "PUT",
                update_uri(),
                update_body(
                    None,
                    Some(consumer_group_update(json!([".*"]), json!([pattern]))),
                ),
                "consumerGroupsToExclude",
            ),
        ];

        for (case, method, uri, body, member) in rows {
            // A pattern past the bound the MODEL puts on a topic-selection pattern never
            // reaches the service's own reading of it on those members: the body is
            // refused off the wire, which is rule 1's subject.
            if !every_member_carries_it && member.starts_with("topics") {
                continue;
            }
            let case = format!("{case}/{pattern_case}");
            let reply = emulator.call(method, &uri, Some(body)).await;
            let expected = invalid_regex_message(pattern);
            assert_eq!(
                (reply.status, reply.error_code(), reply.error_message()),
                (400, "BadRequestException", expected.as_str()),
                "case {case}: expected 400 BadRequestException {expected:?}, got {} {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.at("/invalidParameter").as_str(),
                Some(member),
                "case {case}: expected the refusal to name {member} at fault, got {}",
                reply.body
            );
        }
    }

    // CONTROL: a pattern AT the longest length the service reads, and one the compiler
    // reads, are admitted — so the rows above are refusals of the pattern rather than of
    // the request. The update is answered about the version it quoted over a replicator
    // this endpoint holds nothing for, which is the answer a body it ADMITTED earns.
    let longest = "g".repeat(MAX_SELECTION_PATTERN_LENGTH);
    for (case, body) in [
        ("the longest readable pattern", longest.clone()),
        ("a pattern the compiler reads", "orders.*".to_string()),
    ] {
        let reply = emulator
            .call(
                "PUT",
                &update_uri(),
                Some(update_body(
                    Some(topic_update(json!([".*"]), json!([body.clone()]))),
                    Some(consumer_group_update(json!([".*"]), json!([body]))),
                )),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code(), reply.error_message()),
            (400, "BadRequestException", "Invalid parameter currentVersion."),
            "case {case}: an admitted body must be answered about the version it quoted, \
             got {} {}",
            reply.status,
            reply.body
        );
    }

    // And nothing the refused creates asked for was registered.
    let listed = emulator
        .call("GET", "/replication/v1/replicators", None)
        .await;
    assert_eq!(
        listed.at("/replicators").as_array().map(Vec::len),
        Some(0),
        "a refused create must register no replicator, got {}",
        listed.body
    );
}
