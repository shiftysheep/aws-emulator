// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for Amazon MQ, and which the account's CloudTrail republishes onto
//! the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `amazonmq.amazonaws.com` here — recorded in the account's event
//! history whether or not a trail exists, a call the service served and a call its handler
//! refused alike, each carrying the operation's modelled name, the Region the call was signed
//! for, the account it was served for, the operation's own `readOnly`, the parameters it was
//! dispatched with under CloudTrail's lower-first-letter spelling of the model (with the
//! credential material the request carried replaced by CloudTrail's redaction literal), what a
//! mutating call answered, and, for a refusal, the error code the caller was answered with.
//! That record is the `detail` of the event the fan-out publishes, so what a rule written over
//! this service's control plane receives is exactly what a lookup reports; the channel the
//! events travel is driven end to end by `core/router/tests/all/cloudtrail_amazonmq_api_call_events.rs`.
//!
//! The rows span what the rule generalises over: which operation was called (a create, a read
//! of one resource, a listing that names no resource at all, a write whose answer declares no
//! member, and a create carrying credential material), the two outcomes a call can have, and
//! the two kinds of call — one that only REPORTS what the account holds and one that CHANGES
//! it.
//!
//! Every call goes over the wire through the production dispatch path exactly as a client's
//! would, and the records are read back out of the SHARED log in the engine the service was
//! mounted on: the one store CloudTrail's `LookupEvents` reports and the one the fan-out is
//! built from.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use crate::broker_lifecycle::{authorization, create_body};

/// The Region every call of this suite is signed for, which is the Region its record belongs
/// to.
const REGION: &str = "eu-west-2";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test: Amazon MQ names itself `amazonmq` to CloudTrail and
/// to EventBridge, whatever the name a request is addressed and signed under.
const EVENT_SOURCE: &str = "amazonmq.amazonaws.com";

/// The account every resource of this emulator belongs to, as a record's `recipientAccountId`
/// carries it.
const ACCOUNT: &str = "000000000000";

/// The literal CloudTrail stores in place of a value its records withhold, spelled here rather
/// than imported so a wrong constant in the implementation cannot make this suite pass.
const HIDDEN: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// One emulator with one shared engine, serving `mq` over the production dispatch path, with
/// the engine kept so the records the calls append can be read back.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(service_com_amazonaws_mq_mq::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// One call over the wire, as its status, the error class a client branches on and its
    /// parsed body.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, Value) {
        let payload = body
            .map(|body| Bytes::from(body.to_string()))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://mq.{REGION}.amazonaws.com{path}"))
            .header("authorization", authorization(REGION))
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let class = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, class, parsed)
    }

    /// Every record the shared log holds, oldest first.
    fn recorded(&self) -> Vec<ManagementEvent> {
        let log = self.engine.state::<ManagementEventLog>();
        let guard = log.lock();
        guard.iter().cloned().collect()
    }
}

/// One call under test and what its record must carry.
struct Row {
    case: &'static str,
    /// The operation the call resolves, which is the record's `eventName`.
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// Whether the record must carry an `errorCode`, which is the class the caller was
    /// answered with.
    refused: bool,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// Pointers its `responseElements` must hold a value at; empty for a call whose record
    /// carries none — a read, a call that was refused, and a mutation whose output declares no
    /// member at all.
    response: Vec<&'static str>,
}

/// Drive one row, assert the caller's own answer, and hand back the record the call appended to
/// the account's log together with the class the caller was answered with.
async fn served(audited: &Audited, row: &Row) -> (Value, String) {
    let before = audited.recorded().len();
    let (status, class, answered) = audited
        .call(row.method, &row.path, row.body.clone())
        .await;
    assert_eq!(
        status, row.status,
        "case {:?}: expected HTTP {}, got {status} with {answered}",
        row.case, row.status
    );
    let after = audited.recorded();
    let appended = after.len() - before;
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
    (record, class)
}

/// Hold one record to everything the rule says it carries.
fn assert_recorded(row: &Row, record: &Value, answered_class: &str) {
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
    // A dotted `eventVersion`, which is the form CloudTrail stamps on every record.
    assert!(
        record["eventVersion"]
            .as_str()
            .is_some_and(|version| version.split('.').count() == 2
                && version
                    .split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))),
        "case {case:?}: expected a dotted eventVersion, got {record}"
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
/// management event of `amazonmq.amazonaws.com` in the account's event history, carrying the
/// operation's name, the Region and the account the call was served for, the operation's own
/// `readOnly`, the parameters it was dispatched with (credential material withheld), what a
/// mutating call answered and, for a refusal, the class the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let audited = Audited::new();

    // The configuration the reads below address, created through the API.
    let (status, _, created) = audited
        .call(
            "POST",
            "/v1/configurations",
            Some(json!({ "name": "audited-read-target", "engineType": "ACTIVEMQ" })),
        )
        .await;
    assert_eq!(status, 200, "setup: the create must be served, got {created}");
    let configuration_id = created["id"]
        .as_str()
        .expect("a created configuration carries its id")
        .to_string();

    let rows = vec![
        Row {
            case: "a create the service served",
            operation: "CreateConfiguration",
            method: "POST",
            path: "/v1/configurations".to_string(),
            body: Some(json!({ "name": "audited-create", "engineType": "ACTIVEMQ" })),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![
                ("/name", json!("audited-create")),
                ("/engineType", json!("ACTIVEMQ")),
            ],
            response: vec![
                "/id",
                "/arn",
                "/name",
                "/authenticationStrategy",
                "/latestRevision/revision",
            ],
        },
        Row {
            case: "a create the handler refused on a member's value",
            operation: "CreateConfiguration",
            method: "POST",
            path: "/v1/configurations".to_string(),
            body: Some(json!({ "name": "audited-refused", "engineType": "NOTANENGINE" })),
            status: 400,
            read_only: false,
            refused: true,
            parameters: vec![("/name", json!("audited-refused"))],
            response: Vec::new(),
        },
        Row {
            case: "a read of one resource the account holds",
            operation: "DescribeConfiguration",
            method: "GET",
            path: format!("/v1/configurations/{configuration_id}"),
            body: None,
            status: 200,
            read_only: true,
            refused: false,
            parameters: vec![("/configurationId", json!(&configuration_id))],
            response: Vec::new(),
        },
        Row {
            case: "a read of a resource nothing resolves, which the handler refused",
            operation: "DescribeConfiguration",
            method: "GET",
            path: "/v1/configurations/c-00000000-0000-0000-0000-000000000000".to_string(),
            body: None,
            status: 404,
            read_only: true,
            refused: true,
            parameters: vec![(
                "/configurationId",
                json!("c-00000000-0000-0000-0000-000000000000"),
            )],
            response: Vec::new(),
        },
        Row {
            case: "a listing that names no resource at all",
            operation: "ListConfigurations",
            method: "GET",
            path: "/v1/configurations".to_string(),
            body: None,
            status: 200,
            read_only: true,
            refused: false,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Row {
            case: "a create carrying the credential material of a broker's own user",
            operation: "CreateBroker",
            method: "POST",
            path: "/v1/brokers".to_string(),
            body: Some(create_body("audited-broker")),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![
                ("/brokerName", json!("audited-broker")),
                ("/users/0/username", json!("admin")),
                // The password the request carried is never stored: the record shows the
                // member was carried and holds CloudTrail's literal in place of its value.
                ("/users/0/password", json!(HIDDEN)),
            ],
            response: vec!["/brokerId", "/brokerArn"],
        },
        Row {
            case: "a write whose own answer declares no member",
            operation: "CreateTags",
            method: "POST",
            path: format!(
                "/v1/tags/arn:aws:mq:{REGION}:{ACCOUNT}:configuration:{configuration_id}"
            ),
            body: Some(json!({ "tags": { "owner": "audit-suite" } })),
            status: 204,
            read_only: false,
            refused: false,
            parameters: vec![("/tags/owner", json!("audit-suite"))],
            response: Vec::new(),
        },
    ];

    for row in &rows {
        let (record, answered_class) = served(&audited, row).await;
        assert_recorded(row, &record, &answered_class);
    }
}

/// RULE: the event the fan-out publishes for a recorded call names the serving service as
/// EventBridge names it — the record's own `eventSource` with its `.amazonaws.com` suffix
/// replaced by the `aws.` prefix — so a rule written for `aws.amazonmq` is the rule an Amazon MQ
/// management event reaches.
#[test]
fn the_published_source_is_this_services_event_source_as_eventbridge_names_it() {
    let published = service_common::api_call_events::event_source_of(
        service_com_amazonaws_mq_mq::service::management_events::EVENT_SOURCE,
    );
    assert_eq!(
        published, "aws.amazonmq",
        "expected the fan-out of an Amazon MQ call to be published under aws.amazonmq, got \
         {published:?}"
    );
}
