// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for AWS Cloud Map, and which the account's CloudTrail republishes
//! onto the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `servicediscovery.amazonaws.com` here — recorded in the
//! account's event history whether or not a trail exists, a call the service served and a
//! call its handler refused alike, each carrying the operation's modelled name, the Region
//! the call was signed for, the account it was served for, the operation's own `readOnly`,
//! the parameters it was dispatched with under CloudTrail's lower-first-letter spelling of
//! the model, what a mutating call answered, and, for a refusal, the error code the caller
//! was answered with. That record is the `detail` of the event the fan-out publishes, so what
//! a rule written over this service's control plane receives is exactly what a lookup
//! reports. A call on the CONTENTS of a namespace — the discovery reads the model hosts on
//! this service's own data endpoint — is no management event of the account and is recorded
//! in event history not at all.
//!
//! The rows span what the rule generalises over: which operation was called (a create, a read
//! of one resource, a listing that names no resource at all, a write carrying a collection
//! member, and a discovery read of the data plane), the two outcomes a call can have, and the
//! two kinds of call — one that only REPORTS what the account holds and one that CHANGES it.
//!
//! Every call goes over the wire through the shared harness exactly as a client's would, and
//! the records are read back out of the SHARED log in the engine the service was mounted on:
//! the one store CloudTrail's `LookupEvents` reports and the one the fan-out is built from.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloud_map_core::{call, emulator_with_engine, namespace, ok, REGION};

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test (the model's own
/// `awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "servicediscovery.amazonaws.com";

/// The account every resource of this emulator belongs to, as a record's
/// `recipientAccountId` carries it.
const ACCOUNT: &str = "000000000000";

/// Every record the shared log holds, oldest first.
fn recorded(engine: &Arc<engine::InMemoryEngine>) -> Vec<ManagementEvent> {
    let log = engine.state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    /// The operation the call names, which is the record's `eventName`.
    operation: &'static str,
    body: Value,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// Whether the call is a management event of the account at all.
    recorded: bool,
    /// Whether the record must carry an `errorCode`, which is the class the caller was
    /// answered with.
    refused: bool,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// Pointers its `responseElements` must hold a value at; empty for a call whose record
    /// carries none — a read, or a call that was refused.
    response: Vec<&'static str>,
}

/// Drive one row, assert the caller's own answer, and hand back the record the call appended
/// to the account's log — `None` for a call that is no management event.
async fn served(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Audited,
) -> Option<(Value, String)> {
    let before = recorded(engine).len();
    let (status, answered) = call(router, row.operation, row.body.clone()).await;
    assert_eq!(
        status, row.status,
        "case {:?}: expected HTTP {}, got {status} with {answered}",
        row.case, row.status
    );
    let after = recorded(engine);
    let appended = after.len() - before;
    if !row.recorded {
        assert_eq!(
            appended, 0,
            "case {:?}: expected no management event for a call of the data plane, got \
             {appended} new record(s)",
            row.case
        );
        return None;
    }
    assert_eq!(
        appended, 1,
        "case {:?}: expected the served call to append exactly one management event, got \
         {appended} new record(s)",
        row.case
    );
    let record = after
        .last()
        .expect("the log holds the record just appended")
        .to_cloudtrail_event_json();
    let answered_class = answered["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    Some((record, answered_class))
}

/// Hold one record to everything the rule says it carries.
fn assert_recorded(row: &Audited, record: &Value, answered_class: &str) {
    let case = row.case;
    for (member, expected) in [
        ("eventSource", json!(EVENT_SOURCE)),
        ("eventName", json!(row.operation)),
        ("awsRegion", json!(REGION)),
        ("recipientAccountId", json!(ACCOUNT)),
        ("readOnly", json!(row.read_only)),
        ("eventCategory", json!("Management")),
        ("eventType", json!("AwsApiCall")),
        ("managementEvent", json!(true)),
    ] {
        assert_eq!(
            record[member], expected,
            "case {case:?}: expected {member} {expected}, got {record}"
        );
    }
    assert!(
        record["eventID"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected a non-empty eventID, got {record}"
    );
    assert!(
        record["eventTime"]
            .as_str()
            .is_some_and(|at| at.ends_with('Z')),
        "case {case:?}: expected a Z-suffixed eventTime, got {record}"
    );
    if row.refused {
        assert_eq!(
            record["errorCode"],
            json!(answered_class),
            "case {case:?}: expected the record to carry the class the caller was answered \
             with ({answered_class:?}), got {record}"
        );
    } else {
        let code = record.get("errorCode").unwrap_or(&Value::Null);
        assert!(
            code.is_null(),
            "case {case:?}: expected no errorCode on a served call, got {record}"
        );
    }
    for (pointer, expected) in &row.parameters {
        let found = record["requestParameters"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected requestParameters{pointer} {expected}, got {record}"
        );
    }
    if row.response.is_empty() {
        let answered = record.get("responseElements").unwrap_or(&Value::Null);
        assert!(
            answered.is_null(),
            "case {case:?}: expected no responseElements, got {record}"
        );
    }
    for pointer in &row.response {
        let found = record["responseElements"].pointer(pointer);
        assert!(
            found.is_some_and(|value| !value.is_null()),
            "case {case:?}: expected responseElements{pointer} to carry a value, got {record}"
        );
    }
}

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `servicediscovery.amazonaws.com` in the account's event history,
/// carrying the operation's name, the Region and the account the call was served for, the
/// operation's own `readOnly`, the parameters it was dispatched with, what a mutating call
/// answered and, for a refusal, the class the caller was answered with; a discovery read of
/// the data plane is recorded nowhere.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let (router, engine) = emulator_with_engine();

    // The resources the reads and the tag write below address, created through the API.
    let (_, namespace_id) = namespace(&router, "audited-namespace").await;
    let read = ok(&router, "GetNamespace", json!({ "Id": &namespace_id })).await;
    let namespace_arn = read["Namespace"]["Arn"]
        .as_str()
        .expect("a stored namespace carries its ARN")
        .to_string();

    let rows = vec![
        Audited {
            case: "a create the service served",
            operation: "CreateHttpNamespace",
            body: json!({
                "Name": "audited-create",
                "CreatorRequestId": "audited-create-token",
                "Tags": [{ "Key": "owner", "Value": "audit-suite" }],
            }),
            status: 200,
            read_only: false,
            recorded: true,
            refused: false,
            parameters: vec![
                ("/name", json!("audited-create")),
                ("/creatorRequestId", json!("audited-create-token")),
                ("/tags/0/key", json!("owner")),
            ],
            response: vec!["/operationId"],
        },
        Audited {
            case: "a create of a name the account already holds, which the handler refused",
            operation: "CreateHttpNamespace",
            body: json!({ "Name": "audited-create", "CreatorRequestId": "audited-repeat" }),
            status: 400,
            read_only: false,
            recorded: true,
            refused: true,
            parameters: vec![("/name", json!("audited-create"))],
            response: Vec::new(),
        },
        Audited {
            case: "a read of one resource the account holds",
            operation: "GetNamespace",
            body: json!({ "Id": &namespace_id }),
            status: 200,
            read_only: true,
            recorded: true,
            refused: false,
            parameters: vec![("/id", json!(&namespace_id))],
            response: Vec::new(),
        },
        Audited {
            case: "a read of a resource nothing resolves, which the handler refused",
            operation: "GetNamespace",
            body: json!({ "Id": "ns-auditedabsent000" }),
            status: 400,
            read_only: true,
            recorded: true,
            refused: true,
            parameters: vec![("/id", json!("ns-auditedabsent000"))],
            response: Vec::new(),
        },
        Audited {
            case: "a listing that names no resource at all",
            operation: "ListNamespaces",
            body: json!({}),
            status: 200,
            read_only: true,
            recorded: true,
            refused: false,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Audited {
            case: "a write carrying a collection member",
            operation: "TagResource",
            body: json!({
                "ResourceARN": &namespace_arn,
                "Tags": [{ "Key": "audited", "Value": "yes" }],
            }),
            status: 200,
            read_only: false,
            recorded: true,
            refused: false,
            parameters: vec![
                ("/resourceARN", json!(&namespace_arn)),
                ("/tags/0/key", json!("audited")),
            ],
            response: Vec::new(),
        },
        Audited {
            case: "a discovery read of the data plane, which is no management event",
            operation: "DiscoverInstances",
            body: json!({
                "NamespaceName": "audited-namespace",
                "ServiceName": "audited-absent-service",
            }),
            status: 200,
            read_only: true,
            recorded: false,
            refused: false,
            parameters: Vec::new(),
            response: Vec::new(),
        },
    ];

    for row in &rows {
        if let Some((record, answered_class)) = served(&router, &engine, row).await {
            assert_recorded(row, &record, &answered_class);
        }
    }
}

/// RULE: the calls this service serves that are NO management event of the account are exactly
/// the discovery reads the model hosts on its own data endpoint — a read of the CONTENTS of a
/// namespace the control plane already holds. The set is spelled here independently of the
/// crate under test, so an operation added to it (or dropped from it) fails this.
#[test]
fn the_calls_recorded_nowhere_are_the_data_endpoints_own_reads() {
    let census = service_com_amazonaws_servicediscovery_route53autonaming_v20170314::service
        ::management_events::DATA_PLANE_OPERATIONS;
    assert_eq!(
        census,
        ["DiscoverInstances", "DiscoverInstancesRevision"],
        "expected the two discovery reads to be the calls recorded nowhere, got {census:?}"
    );
}

/// The `{Service}` label of this service's `rpcv2Cbor` paths, which is also the `X-Amz-Target`
/// prefix of its `awsJson1_1` framing (`smithy_query(query="service_info")` -> service
/// `Route53AutoNaming_v20170314`).
const SERVICE_LABEL: &str = "Route53AutoNaming_v20170314";

/// One `rpcv2Cbor` call carrying `members` as its input: the operation in the request PATH and
/// the body as CBOR, which is what a client of that protocol sends.
async fn cbor_call(
    router: &MultiServiceRouter,
    operation: &str,
    members: &[(&str, &str)],
) -> (u16, Vec<u8>) {
    let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
    encoder.begin_map();
    for (name, value) in members {
        encoder.str(name).str(value);
    }
    encoder.end();
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/servicediscovery/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=unsigned"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/service/{SERVICE_LABEL}/operation/{operation}"))
        .header("smithy-protocol", "rpc-v2-cbor")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .header("authorization", authorization)
        .body(bytes::Bytes::from(encoder.into_writer()))
        .expect("a well-formed rpc-v2-cbor request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body().to_vec())
}

/// RULE: the record is built from the operation's OWN input and outcome whichever of this
/// service's two wire protocols the call arrived in, so a client speaking `rpcv2Cbor` is
/// recorded exactly as one speaking `awsJson1_1` is.
#[tokio::test]
async fn a_call_is_recorded_whichever_protocol_it_arrived_in() {
    let (router, engine) = emulator_with_engine();
    for (case, protocol) in [("awsJson1_1", false), ("rpcv2Cbor", true)] {
        let name = format!("audited-{case}-namespace").to_lowercase();
        let before = recorded(&engine).len();
        if protocol {
            let (status, body) =
                cbor_call(&router, "CreateHttpNamespace", &[("Name", &name)]).await;
            assert_eq!(
                status,
                200,
                "case {case:?}: the create must be served, got {status} with {} byte(s)",
                body.len()
            );
        } else {
            ok(&router, "CreateHttpNamespace", json!({ "Name": &name })).await;
        }
        let after = recorded(&engine);
        assert_eq!(
            after.len(),
            before + 1,
            "case {case:?}: expected the call to append exactly one management event, got {} \
             new record(s)",
            after.len() - before
        );
        let record = after
            .last()
            .expect("the log holds the record just appended")
            .to_cloudtrail_event_json();
        for (member, expected) in [
            ("eventName", json!("CreateHttpNamespace")),
            ("eventSource", json!(EVENT_SOURCE)),
            ("readOnly", json!(false)),
        ] {
            assert_eq!(
                record[member], expected,
                "case {case:?}: expected {member} {expected}, got {record}"
            );
        }
        assert_eq!(
            record["requestParameters"]["name"],
            json!(&name),
            "case {case:?}: expected the record to carry the name the call was dispatched \
             with, got {record}"
        );
    }
}
