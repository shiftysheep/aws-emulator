// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the connection record a cross-cluster connection request's
//! REFUSAL is answered with, and for what that decision leaves the source owner's view
//! of the same connection holding.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`], the connection request
//! helpers from [`super::cross_cluster_connections`] and the decision calls from
//! [`super::connection_decisions`]; this suite adds no second copy of any of them.
//!
//! RULE: a request that WAITS for the destination owner's decision can be refused, and
//! the refusal is answered with the one stored connection record — its id, the status
//! the refusal put it in, and BOTH domain references in full: the domain name, the
//! account that owns it and the Region it is in, exactly as the create resolved them.
//! Taking that decision changes the lifecycle of the record and nothing else about it,
//! so the properties the connection holds go on being reported by the source owner's
//! view while the refusal is carried out and after it has come to rest.
//!
//! The suite therefore spans a TABLE of requests differing in how each reference names
//! its account and its Region (neither, the Region alone, both, and a destination owned
//! by another account), in the connection mode and in the properties the create named —
//! and asserts, on each, the record the refusal answers with and the properties reported
//! before and after the decision. What the refused record goes on answering to a repeat
//! decision is asserted in [`super::connection_decisions`]; the properties a create
//! resolves are tabulated in [`super::cross_cluster_connection_properties`].

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CONNECTION_MODE_DIRECT, CONNECTION_MODE_VPC_ENDPOINT, CONNECTION_STATUS_PENDING_ACCEPTANCE,
    CONNECTION_STATUS_REJECTED, CONNECTION_STATUS_REJECTING, SKIP_UNAVAILABLE_DISABLED,
    SKIP_UNAVAILABLE_ENABLED,
};

use super::connection_decisions::{by_id, inbound_status, reject, status_code};
use super::cross_cluster_connections::{
    create_connection, created_domain, describe_connections, domain_info, reported, ACCOUNT, REGION,
};
use super::domain_lifecycle::{poll_until, Emulator};

/// The destination domain every row's request is addressed to.
const DESTINATION: &str = "ref-destination";

/// An account other than the one this emulator serves, so one row's destination
/// reference names an owner that is not the caller's.
const OTHER_ACCOUNT: &str = "210987654321";

/// One request to refuse: what makes this row differ from its siblings, the alias and
/// the source domain, the two references sent with the ones expected back in the
/// refused record, the `ConnectionMode` sent (absent where `None`) and the properties
/// sent with the ones the connection then holds.
struct Row {
    case: &'static str,
    alias: &'static str,
    source: &'static str,
    local: Value,
    expected_local: Value,
    remote: Value,
    expected_remote: Value,
    mode: Option<&'static str>,
    properties: Option<Value>,
    expected_properties: Value,
}

/// The cross-cluster-search container with `SkipUnavailable` at `setting`.
///
/// `ConnectionProperties` carries `Endpoint` and `CrossClusterSearch`, and
/// `SkipUnavailableStatus` is `ENABLED | DISABLED`, from this service's Smithy model
/// (`smithy_query(query="shape",shape="ConnectionProperties,SkipUnavailableStatus")`).
fn skipping(setting: &str) -> Value {
    json!({ "CrossClusterSearch": { "SkipUnavailable": setting } })
}

/// One row per way a refused request's two references and properties can differ.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "references naming only their domains, and no mode or properties",
            alias: "ref-bare",
            source: "ref-source-a",
            local: domain_info("ref-source-a", None, None),
            expected_local: domain_info("ref-source-a", Some(ACCOUNT), Some(REGION)),
            remote: domain_info(DESTINATION, None, None),
            expected_remote: domain_info(DESTINATION, Some(ACCOUNT), Some(REGION)),
            mode: None,
            properties: None,
            expected_properties: skipping(SKIP_UNAVAILABLE_ENABLED),
        },
        Row {
            case: "a destination owned by another account, named in another Region",
            alias: "ref-other-owner",
            source: "ref-source-b",
            local: domain_info("ref-source-b", Some(ACCOUNT), None),
            expected_local: domain_info("ref-source-b", Some(ACCOUNT), Some(REGION)),
            remote: domain_info(DESTINATION, Some(OTHER_ACCOUNT), Some("eu-west-1")),
            expected_remote: domain_info(DESTINATION, Some(OTHER_ACCOUNT), Some("eu-west-1")),
            mode: Some(CONNECTION_MODE_DIRECT),
            properties: Some(skipping(SKIP_UNAVAILABLE_DISABLED)),
            expected_properties: skipping(SKIP_UNAVAILABLE_DISABLED),
        },
        Row {
            case: "the other connection mode, with the endpoint property that mode is for",
            alias: "ref-vpc",
            source: "ref-source-c",
            local: domain_info("ref-source-c", None, Some("ap-south-1")),
            expected_local: domain_info("ref-source-c", Some(ACCOUNT), Some("ap-south-1")),
            remote: domain_info(DESTINATION, None, Some("ap-south-1")),
            expected_remote: domain_info(DESTINATION, Some(ACCOUNT), Some("ap-south-1")),
            mode: Some(CONNECTION_MODE_VPC_ENDPOINT),
            properties: Some(json!({ "Endpoint": "vpc-peer.ap-south-1.es.amazonaws.com" })),
            expected_properties: json!({ "Endpoint": "vpc-peer.ap-south-1.es.amazonaws.com" }),
        },
    ]
}

/// The create body a row asks for.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "ConnectionAlias": row.alias,
        "LocalDomainInfo": row.local,
        "RemoteDomainInfo": row.remote,
    });
    if let Some(mode) = row.mode {
        body["ConnectionMode"] = json!(mode);
    }
    if let Some(properties) = &row.properties {
        body["ConnectionProperties"] = properties.clone();
    }
    body
}

/// The properties the source owner's report gives `id`, with the case named on failure.
async fn reported_properties(emulator: &Emulator, case: &str, id: &str) -> Value {
    let answer = describe_connections(emulator, by_id(id)).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeOutboundConnections to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    let connection = reported(&answer, case, id).unwrap_or_else(|| {
        panic!("case {case}: the connection {id:?} must be reported, got {:?}", answer.body)
    });
    connection["ConnectionProperties"].clone()
}

#[tokio::test]
async fn refusing_a_waiting_request_answers_with_the_whole_stored_record() {
    let emulator = Emulator::new();
    created_domain(&emulator, DESTINATION).await;
    let table = rows();
    for row in &table {
        created_domain(&emulator, row.source).await;
    }

    let mut created: Vec<String> = Vec::new();
    for row in &table {
        let answer = create_connection(&emulator, create_body(row)).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected CreateOutboundConnection to answer 200, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        assert_eq!(
            answer.body["ConnectionProperties"], row.expected_properties,
            "case {}: expected the create to answer with the properties {:?}, got {:?}",
            row.case, row.expected_properties, answer.body["ConnectionProperties"]
        );
        let id = answer.body["ConnectionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected a ConnectionId, got {:?}",
                    row.case, answer.body
                )
            })
            .to_string();
        created.push(id);
    }

    // Nothing but the clock brings a validated request to the point of being decided, so
    // each case waits for that STATUS rather than for a stretch of time.
    for (row, id) in table.iter().zip(created.iter()) {
        poll_until(row.case, || async {
            inbound_status(&emulator, row.case, id).await.as_deref()
                == Some(CONNECTION_STATUS_PENDING_ACCEPTANCE)
        })
        .await;
    }

    for (row, id) in table.iter().zip(created.iter()) {
        let case = row.case;
        let answer = reject(&emulator, id).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected RejectInboundConnection on a waiting request to answer 200, \
             got {} with {:?}",
            answer.status, answer.body
        );
        let refused = &answer.body["Connection"];
        assert_eq!(
            refused["ConnectionId"],
            json!(id),
            "case {case}: expected the answer to carry the refused connection {id:?}, got {:?}",
            answer.body
        );
        // Carrying the refusal out is work the service does, and that span is never
        // zero, so a caller acting straight after the decision sees it in process.
        assert_eq!(
            status_code(refused, case),
            CONNECTION_STATUS_REJECTING,
            "case {case}: expected a refused request at {CONNECTION_STATUS_REJECTING}, got {:?}",
            refused["ConnectionStatus"]
        );
        // A request this owner refused is a decision about a connection rather than a
        // connection the service has put in place, so it has nothing to report about it.
        assert_eq!(
            refused["ConnectionStatus"]["Message"],
            Value::Null,
            "case {case}: expected no information about a connection never put in place, got {:?}",
            refused["ConnectionStatus"]
        );
        assert_eq!(
            refused["LocalDomainInfo"], row.expected_local,
            "case {case}: expected the source reference {:?}, got {:?}",
            row.expected_local, refused["LocalDomainInfo"]
        );
        assert_eq!(
            refused["RemoteDomainInfo"], row.expected_remote,
            "case {case}: expected the destination reference {:?}, got {:?}",
            row.expected_remote, refused["RemoteDomainInfo"]
        );
        assert_eq!(
            refused["ConnectionMode"],
            json!(row.mode.unwrap_or(CONNECTION_MODE_DIRECT)),
            "case {case}: expected ConnectionMode {:?}, got {:?}",
            row.mode.unwrap_or(CONNECTION_MODE_DIRECT),
            refused["ConnectionMode"]
        );

        // The decision moved the record's lifecycle on and left everything else it holds
        // where it was: the source owner's view reports the same properties as before.
        assert_eq!(
            reported_properties(&emulator, case, id).await,
            row.expected_properties,
            "case {case}: expected the refusal to leave the connection's properties as they were"
        );
    }

    // The refusal comes to rest on the clock alone, and the record of it still holds the
    // properties the connection was created with.
    for (row, id) in table.iter().zip(created.iter()) {
        poll_until(row.case, || async {
            inbound_status(&emulator, row.case, id).await.as_deref()
                == Some(CONNECTION_STATUS_REJECTED)
        })
        .await;
        assert_eq!(
            reported_properties(&emulator, row.case, id).await,
            row.expected_properties,
            "case {}: expected a refused request at rest to report the properties it holds",
            row.case
        );
    }
}
