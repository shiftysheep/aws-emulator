// SPDX-License-Identifier: CC0-1.0

//! What a CLUSTER CREATE answers a body carrying a token the member's modelled enum
//! does not name.
//!
//! RULE under test: a create whose body carries, for a member targeting a modelled
//! enum, a token outside that enum's value set is refused — before anything the
//! request names is read or resolved — with HTTP 403, error code
//! `AccessDeniedException` and the sentence AWS words an unauthorized request in:
//! the calling principal, the API's own IAM action (`kafka:<ApiName>` for the
//! operation called) and the wildcard resource. The comparison is
//! CASE-SENSITIVE, so a legal value in the wrong case is such a token too; and the
//! same body carrying a value the enum DOES name gets past that refusal and is
//! served.
//!
//! The one exception is a member whose own rule this service states and answers —
//! `ConnectivityInfo$NetworkType`, which a create admits one value of — where that
//! rule's own refusal is the answer for every token that NAMES a network type of
//! this service, in whatever case, and the modelled walk's invalid-body refusal the
//! answer for a token that names none; the last case below pins that boundary.
//!
//! The rows differ along what the rule generalises over: the operation called (the
//! V1 create and the V2 create's provisioned body, whose IAM actions differ), which
//! enum member carries the token and how deep in the body it sits, and what kind of
//! token it is (a value no enum names, a legal value of ANOTHER enum, and a legal
//! value of this one in the wrong case).
//!
//! The router, the `Reply` wrapper and the shared principal come from
//! [`crate::kafka_harness`] and this crate's own state module, so no expected
//! sentence is spelled twice.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::authorization::caller_principal;
use service_com_amazonaws_kafka_kafka::state::CREATE_NETWORK_TYPE_MESSAGE;

use crate::kafka_harness::Emulator;

/// The sentence this service answers a body it could not read as the operation's
/// shape with, which is what a token naming no network type at all earns. Written
/// out here rather than read from the service, so a drift in its own constant fails
/// this suite.
const INVALID_REQUEST_BODY_MESSAGE: &str = "Invalid request body";

/// The resource an authorization decision taken over no resource names.
const ANY_RESOURCE: &str = "*";

/// The whole sentence such a refusal carries: the principal that signed, the action
/// asked for and the resource the decision was taken over, ending there.
fn not_authorized(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource}",
        caller_principal()
    )
}

/// One create, as the two operations bind it: the URI, and the body built around
/// the block the row's member sits in.
#[derive(Debug, Clone, Copy)]
enum Create {
    /// `POST /v1/clusters`, authorized under `kafka:CreateCluster`.
    V1,
    /// `POST /api/v2/clusters`, whose provisioned body nests the same members, and
    /// which is authorized under `kafka:CreateClusterV2`.
    V2,
}

impl Create {
    fn uri(self) -> &'static str {
        match self {
            Self::V1 => "/v1/clusters",
            Self::V2 => "/api/v2/clusters",
        }
    }

    /// The IAM action a call to this operation asks for.
    fn action(self) -> &'static str {
        match self {
            Self::V1 => "kafka:CreateCluster",
            Self::V2 => "kafka:CreateClusterV2",
        }
    }

    /// A body this create would otherwise build a cluster from, with `member` set
    /// to `token` — `member` being the path to it as the WIRE spells it, inside the
    /// provisioned block for the V2 create.
    fn body(self, name: &str, member: &[&str], token: &Value) -> Value {
        let mut provisioned = json!({
            "kafkaVersion": "3.9.x",
            "numberOfBrokerNodes": 3,
            "brokerNodeGroupInfo": {
                "instanceType": "kafka.m5.large",
                "clientSubnets": ["subnet-a", "subnet-b", "subnet-c"],
            },
        });
        set_at(&mut provisioned, member, token.clone());
        match self {
            Self::V1 => {
                let mut body = provisioned;
                body["clusterName"] = json!(name);
                body
            }
            Self::V2 => json!({ "clusterName": name, "provisioned": provisioned }),
        }
    }
}

/// Set `path` in `body` to `token`, creating the structures on the way.
fn set_at(body: &mut Value, path: &[&str], token: Value) {
    let Some((last, leading)) = path.split_last() else {
        return;
    };
    let mut carried = body;
    for step in leading {
        if !carried[*step].is_object() {
            carried[*step] = json!({});
        }
        carried = carried
            .get_mut(*step)
            .expect("the step was just made an object");
    }
    carried[*last] = token;
}

/// One row: the member carrying the token, the token, and what the answer must be.
struct Row {
    case: &'static str,
    /// The member's path inside the create's own body (the V2 create nests it under
    /// `provisioned`), as the wire spells those members.
    member: &'static [&'static str],
    token: Value,
    /// A value of the same member the enum DOES name, so the row can show the same
    /// body is served once the token is one.
    legal: Value,
}

/// The rows. Each member's value set is the one its enum names, from
/// `smithy_query(query="closure",operation="CreateCluster")`:
/// `EnhancedMonitoring` DEFAULT|PER_BROKER|PER_TOPIC_PER_BROKER|PER_TOPIC_PER_PARTITION,
/// `StorageMode` LOCAL|TIERED, `BrokerAZDistribution` DEFAULT, `ClientBroker`
/// TLS|TLS_PLAINTEXT|PLAINTEXT and `RebalancingStatus` PAUSED|ACTIVE.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a monitoring level no enum names",
            member: &["enhancedMonitoring"],
            token: json!("PER_CLUSTER"),
            legal: json!("PER_TOPIC_PER_PARTITION"),
        },
        Row {
            case: "a legal monitoring level in the wrong case",
            member: &["enhancedMonitoring"],
            token: json!("per_broker"),
            legal: json!("PER_BROKER"),
        },
        Row {
            case: "a storage mode no enum names",
            member: &["storageMode"],
            token: json!("ARCHIVE"),
            legal: json!("TIERED"),
        },
        Row {
            case: "a legal storage mode in the wrong case",
            member: &["storageMode"],
            token: json!("tiered"),
            legal: json!("TIERED"),
        },
        Row {
            case: "a broker distribution no enum names",
            member: &["brokerNodeGroupInfo", "brokerAZDistribution"],
            token: json!("SPREAD"),
            legal: json!("DEFAULT"),
        },
        Row {
            case: "a client-broker setting that is a legal value of another enum",
            member: &["encryptionInfo", "encryptionInTransit", "clientBroker"],
            token: json!("TIERED"),
            legal: json!("TLS"),
        },
        Row {
            case: "a rebalancing status in the wrong case",
            member: &["rebalancing", "status"],
            token: json!("active"),
            legal: json!("ACTIVE"),
        },
    ]
}

/// The cluster names this suite's region holds, in the order the listing reports
/// them.
async fn listed_names(emulator: &Emulator) -> Vec<String> {
    emulator
        .list("")
        .await
        .at("/clusterInfoList")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("clusterName").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// RULE: an unmodelled enum token in a cluster create is refused 403
/// `AccessDeniedException` naming the caller, the called API's action and the
/// wildcard — and the same body with a value the enum names is served.
#[tokio::test]
async fn an_enum_token_the_model_does_not_name_is_refused_as_unauthorized() {
    let emulator = Emulator::new();
    let mut served: Vec<String> = Vec::new();

    for (index, row) in rows().iter().enumerate() {
        for create in [Create::V1, Create::V2] {
            let case = format!("{:?}/{}", create, row.case);
            let refused_name = format!("enum-token-{index}-{:?}", create).to_lowercase();
            let reply = emulator
                .call(
                    "POST",
                    create.uri(),
                    Some(create.body(&refused_name, row.member, &row.token)),
                )
                .await;
            assert_eq!(
                (
                    reply.status,
                    reply.error_code(),
                    reply.error_message().to_string()
                ),
                (
                    403,
                    "AccessDeniedException",
                    not_authorized(create.action(), ANY_RESOURCE)
                ),
                "case {case}: expected the authorization refusal for {:?}, got {} {}",
                row.token,
                reply.status,
                reply.body
            );

            // The SAME body with a value the enum names gets past that refusal and
            // builds the cluster, so the refusal is about the token rather than
            // about anything else the body says.
            let served_name = format!("enum-legal-{index}-{:?}", create).to_lowercase();
            let accepted = emulator
                .call(
                    "POST",
                    create.uri(),
                    Some(create.body(&served_name, row.member, &row.legal)),
                )
                .await;
            assert_eq!(
                accepted.status, 200,
                "case {case}: expected the same body with {:?} to be served, got {} {}",
                row.legal, accepted.status, accepted.body
            );
            served.push(served_name);
        }
    }

    // Every refused create registered nothing: the region holds exactly the
    // clusters the served ones minted.
    let mut names = listed_names(&emulator).await;
    names.sort();
    served.sort();
    assert_eq!(
        names, served,
        "expected the refused creates to register nothing, got {names:?}"
    );
}

/// RULE, at the boundary: a member whose own rule this service states keeps that
/// rule's refusal — a token NAMING a network type this service knows, in whatever
/// case, is answered with the sentence stating which one a create brings a cluster
/// up on, naming the member — while a token naming no network type at all is the
/// unreadable body it is, which names no member.
#[tokio::test]
async fn a_member_with_its_own_rule_keeps_that_rules_refusal() {
    let emulator = Emulator::new();
    // The other value the enum names, that value and the admitted one in the wrong
    // case, a token the enum names nowhere, and the empty string. The enum's value
    // set is `service_com_amazonaws_kafka_kafka::ops::types::NETWORK_TYPE_VALUES`
    // (`smithy_query(query="shape",shape="com.amazonaws.kafka#NetworkType")` ->
    // [IPV4, DUAL]).
    let rows: [(&str, &str, Option<&str>); 5] = [
        ("DUAL", CREATE_NETWORK_TYPE_MESSAGE, Some("networkType")),
        ("dual", CREATE_NETWORK_TYPE_MESSAGE, Some("networkType")),
        ("ipv4", CREATE_NETWORK_TYPE_MESSAGE, Some("networkType")),
        ("IPV6", INVALID_REQUEST_BODY_MESSAGE, None),
        ("", INVALID_REQUEST_BODY_MESSAGE, None),
    ];
    for (token, expected, parameter) in rows {
        for create in [Create::V1, Create::V2] {
            let case = format!("{:?}/networkType={token:?}", create);
            let reply = emulator
                .call(
                    "POST",
                    create.uri(),
                    Some(create.body(
                        "enum-network-type",
                        &["brokerNodeGroupInfo", "connectivityInfo", "networkType"],
                        &json!(token),
                    )),
                )
                .await;
            assert_eq!(
                (
                    reply.status,
                    reply.error_code(),
                    reply.error_message().to_string()
                ),
                (400, "BadRequestException", expected.to_string()),
                "case {case}: expected {expected:?}, got {} {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.at("/invalidParameter").as_str(),
                parameter,
                "case {case}: that refusal names {parameter:?} at fault, got {}",
                reply.body
            );
        }
    }
}
