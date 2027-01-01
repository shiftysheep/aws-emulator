// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for MediaConvert.
//!
//! RULE: a service records every control-plane call it serves as a management event of its own
//! event source, whatever that call answered — a call it served and a call its handler refused
//! are both events of the account, each carrying the operation's own `readOnly`, the members
//! the request carried as `requestParameters`, what the call answered as `responseElements`
//! (the resource a mutating call minted, or the error envelope a refused mutating call was
//! answered in — never anything for a call that only REPORTS state, which CloudTrail records
//! with a null `responseElements`), the error code the caller was answered with, and the
//! `requestID` that very response named. A value the serving API withholds — the location of a
//! job's source media, or the data key it is decrypted with — is masked in the record wherever
//! it occurs.
//!
//! The rows span what the rule generalises over: which operation was called (a create of a
//! queue, a repeat of that create, a create of a job, a read of one job, a listing), the two
//! outcomes a served call can have, and the operation's own read/write kind.
//!
//! Every call goes over the real restJson1 wire the way a client's does, and the records are
//! read back out of the SHARED log in the engine the service is mounted on: the one store
//! CloudTrail's `LookupEvents` reports.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use super::job_lifecycle::{settings, ROLE};

/// The region every request in this suite signs for. Deliberately NOT the emulator's default,
/// so a record that carries it proves the Region came from the request itself.
const SIGNED_REGION: &str = "eu-west-2";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test (the model's own
/// `awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "mediaconvert.amazonaws.com";

/// The `eventCategory` of a management event, spelled here independently of the crate under
/// test.
const EVENT_CATEGORY: &str = "Management";

/// The literal a record of a MediaConvert call carries in place of a value the serving API
/// withholds, spelled here independently of the crate under test.
const RECORDED_MASK: &str = "***";

/// Long enough that a job stays `SUBMITTED` for the whole suite, so no case races the clock.
const HELD_IN_SUBMITTED: std::time::Duration = std::time::Duration::from_secs(3_600);

/// The source media every job in this suite is submitted with — the location a record masks.
const INPUT_FILE: &str = "s3://example-bucket/in/audited.mp4";

/// The encrypted data key one job carries: base64 text within the bounds
/// `InputDecryptionSettings$EncryptedDecryptionKey` declares (`length 24..512`, pattern
/// `^[A-Za-z0-9+/]+={0,2}$`). A record masks it.
const ENCRYPTED_DECRYPTION_KEY: &str = "YXVkaXRlZGRhdGFrZXkwMTIzNDU2Nw==";

/// The initialization vector that goes with it: exactly 16 base64 characters, the shorter of
/// the two forms `InputDecryptionSettings$InitializationVector` admits
/// (`^[A-Za-z0-9+/]{22}==$|^[A-Za-z0-9+/]{16}$`). Not key material, so a record carries it as
/// the call sent it.
const INITIALIZATION_VECTOR: &str = "YXVkaXRlZElWMTIz";

/// A router with just this service mounted on a fresh engine, and that engine — which is where
/// the account's management-event log lives.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    engine
        .state::<service_com_amazonaws_mediaconvert_mediaconvert::ComAmazonawsMediaconvertMediaconvertState>()
        .lock()
        .job_settles_after = HELD_IN_SUBMITTED;
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_mediaconvert_mediaconvert::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// What one call answered: its status, the id the response named its request by, and the
/// parsed body.
struct Answered {
    status: u16,
    request_id: String,
    body: Value,
}

/// One restJson1 call, the way a client makes it.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answered {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("mediaconvert.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDMEDIACONVERT/20260101/{SIGNED_REGION}\
                 /mediaconvert/aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let request_id = response
        .headers()
        .get("x-amzn-requestid")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    Answered {
        status,
        request_id,
        body: parsed,
    }
}

/// Every record the shared log holds, newest last.
fn recorded(engine: &engine::InMemoryEngine) -> Vec<ManagementEvent> {
    let log = engine.state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// The ONE record naming request `request_id` — the join a client holding a response makes into
/// event history — as the document CloudTrail reports in an event's `CloudTrailEvent`.
fn joined_by_request_id(case: &str, records: &[ManagementEvent], request_id: &str) -> Value {
    assert!(
        !request_id.is_empty(),
        "case {case:?}: the response named no request id, so no record can be joined to it"
    );
    let found: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.request_id == request_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {}",
        found.len()
    );
    assert_eq!(
        found[0].event_category, EVENT_CATEGORY,
        "case {case:?}: expected a management event, got {:?}",
        found[0].event_category
    );
    found[0].to_cloudtrail_event_json()
}

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    /// The operation's modelled name, which is the `eventName` a lookup filters on.
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs the record's `responseElements` must hold; empty for a record
    /// that must carry no `responseElements` at all.
    response: Vec<(&'static str, Value)>,
}

/// RULE: every control-plane call this service serves — answered or refused — is recorded in the
/// account's event history as a management event of `mediaconvert.amazonaws.com`, carrying the
/// operation's name and read/write kind, the Region the call was signed for, the members the
/// request carried, what the call answered, and the refusal the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let (router, engine) = service();

    let rows = vec![
        Audited {
            case: "a create of a queue the handler serves",
            operation: "CreateQueue",
            method: "POST",
            uri: "/2017-08-29/queues".to_string(),
            body: Some(json!({ "name": "audited", "description": "audited queue" })),
            status: 201,
            read_only: false,
            error_code: None,
            parameters: vec![
                ("/name", json!("audited")),
                ("/description", json!("audited queue")),
            ],
            // The minted queue's own ARN: the identifier an auditor joins the record to the
            // resource by.
            response: vec![(
                "/queue/arn",
                json!(engine::emulator_arn(
                    "mediaconvert",
                    SIGNED_REGION,
                    "queues/audited"
                )),
            )],
        },
        Audited {
            // The second call of the same operation gets a record of its own, so an auditor
            // reconstructing who created what sees both attempts rather than one.
            case: "a repeat of that create under the name the account already holds",
            operation: "CreateQueue",
            method: "POST",
            uri: "/2017-08-29/queues".to_string(),
            body: Some(json!({ "name": "audited", "description": "audited queue" })),
            status: 201,
            read_only: false,
            error_code: None,
            parameters: vec![("/name", json!("audited"))],
            response: vec![("/queue/name", json!("audited"))],
        },
        Audited {
            case: "a create of a job the handler serves",
            operation: "CreateJob",
            method: "POST",
            uri: "/2017-08-29/jobs".to_string(),
            body: Some(json!({
                "role": ROLE,
                "queue": "audited",
                "settings": settings(INPUT_FILE, "_audited"),
            })),
            status: 201,
            read_only: false,
            error_code: None,
            parameters: vec![
                ("/role", json!(ROLE)),
                ("/queue", json!("audited")),
                // The source media's location is withheld from the record, in the parameters
                // the call was dispatched with and in the job it answered alike.
                (
                    "/settings/inputs/0/fileInput",
                    json!(RECORDED_MASK),
                ),
            ],
            response: vec![(
                "/job/settings/inputs/0/fileInput",
                json!(RECORDED_MASK),
            )],
        },
        Audited {
            case: "a read of a job nothing holds, which the handler refuses",
            operation: "GetJob",
            method: "GET",
            uri: "/2017-08-29/jobs/1700000000000-abcdef".to_string(),
            body: None,
            status: 404,
            read_only: true,
            error_code: Some("NotFoundException"),
            parameters: vec![("/id", json!("1700000000000-abcdef"))],
            // A read is recorded with a null `responseElements` whatever it answered.
            response: vec![],
        },
        Audited {
            case: "a listing of a queue nothing holds, which the handler refuses",
            operation: "ListJobs",
            method: "GET",
            uri: "/2017-08-29/jobs?queue=no-such-queue".to_string(),
            body: None,
            status: 404,
            read_only: true,
            error_code: Some("NotFoundException"),
            parameters: vec![("/queue", json!("no-such-queue"))],
            response: vec![],
        },
        Audited {
            case: "a create of a job on a queue nothing holds, which the handler refuses",
            operation: "CreateJob",
            method: "POST",
            uri: "/2017-08-29/jobs".to_string(),
            body: Some(json!({
                "role": ROLE,
                "queue": "no-such-queue",
                "settings": settings(INPUT_FILE, "_refused"),
            })),
            status: 404,
            read_only: false,
            error_code: Some("NotFoundException"),
            parameters: vec![("/queue", json!("no-such-queue"))],
            // A refusal of this service IS a document its clients read the failure out of, so
            // the record of a mutating call reports that document as what the call answered.
            response: vec![
                ("/errorType", json!("NotFoundException")),
                ("/httpStatus", json!(404)),
                (
                    "/message",
                    json!("The resource you specified in queue was not found."),
                ),
                ("/operation", json!("CreateJob")),
            ],
        },
        Audited {
            case: "a listing the handler serves",
            operation: "ListJobs",
            method: "GET",
            uri: "/2017-08-29/jobs".to_string(),
            body: None,
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![],
            // A read reports state and CloudTrail records no `responseElements` for one.
            response: vec![],
        },
    ];

    for row in rows {
        let answered = call(&router, row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected {} to answer {}, got {} with {}",
            row.case, row.operation, row.status, answered.status, answered.body
        );
        let record = joined_by_request_id(row.case, &recorded(&engine), &answered.request_id);
        assert_eq!(
            (
                record.get("eventSource"),
                record.get("eventName"),
                record.get("awsRegion"),
                record.get("readOnly"),
            ),
            (
                Some(&json!(EVENT_SOURCE)),
                Some(&json!(row.operation)),
                Some(&json!(SIGNED_REGION)),
                Some(&json!(row.read_only)),
            ),
            "case {:?}: wrong event identity, got {record}",
            row.case
        );
        assert_eq!(
            record.get("errorCode").and_then(Value::as_str),
            row.error_code,
            "case {:?}: wrong recorded errorCode, got {record}",
            row.case
        );
        // The text a client reads is the `message` of the failure document, which the record
        // reports as `responseElements`: this service hands CloudTrail the code and that
        // document, never a sentence of its own, so no record carries an `errorMessage`.
        assert_eq!(
            record.get("errorMessage"),
            None,
            "case {:?}: a record of this service carries no errorMessage, got {record}",
            row.case
        );
        for (pointer, expected) in &row.parameters {
            assert_eq!(
                record.pointer(&format!("/requestParameters{pointer}")),
                Some(expected),
                "case {:?}: expected requestParameters{pointer} to be {expected}, got {record}",
                row.case
            );
        }
        if row.response.is_empty() {
            assert_eq!(
                record.get("responseElements"),
                Some(&Value::Null),
                "case {:?}: expected no responseElements, got {record}",
                row.case
            );
        } else {
            for (pointer, expected) in &row.response {
                assert_eq!(
                    record.pointer(&format!("/responseElements{pointer}")),
                    Some(expected),
                    "case {:?}: expected responseElements{pointer} to be {expected}, got \
                     {record}",
                    row.case
                );
            }
        }
    }
}

/// RULE: a record names the request the CALLER was answered under, so a client holding a
/// response finds the record of that very call — and two calls of one operation are two
/// records, never one.
///
/// The rows are the two calls of `CreateQueue` the suite above makes, read back by the
/// `eventName` a lookup filters on.
#[tokio::test]
async fn each_call_of_one_operation_is_its_own_record() {
    let (router, engine) = service();
    let mut answered_ids = Vec::new();
    for name in ["twice-one", "twice-two"] {
        let answered = call(
            &router,
            "POST",
            "/2017-08-29/queues",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(
            answered.status, 201,
            "case {name:?}: expected CreateQueue to answer 201, got {} with {}",
            answered.status, answered.body
        );
        answered_ids.push(answered.request_id);
    }

    let records = recorded(&engine);
    let creates: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.call.event_name == "CreateQueue")
        .collect();
    assert_eq!(
        creates.len(),
        2,
        "expected one record per CreateQueue call, got {}",
        creates.len()
    );
    for request_id in &answered_ids {
        let joined = joined_by_request_id("a client joining its own response", &records, request_id);
        assert_eq!(
            joined.get("eventName"),
            Some(&json!("CreateQueue")),
            "case {request_id:?}: expected the record of that very call, got {joined}"
        );
    }
}

/// RULE: a record carries the mask in place of a value this service withholds, wherever that
/// member occurs — so the path to a customer's content and the key that decrypts it reach no
/// audit record, while the record still shows that the call carried them.
///
/// The rows span the two withheld members and the two sides of the one call that carries them:
/// the settings the job was submitted with, and the job the call answered. Every other member of
/// those settings is recorded as the caller sent it, which is what makes this a withholding
/// rather than an unrecorded call.
#[tokio::test]
async fn a_withheld_member_is_masked_wherever_a_record_carries_it() {
    let case = "a job submitted with one encrypted input file";
    let (router, engine) = service();
    // The decryption settings an encrypted input carries, each value within the bounds its
    // member declares (`smithy_query(query="shape",shape="InputDecryptionSettings")`: a base64
    // `encryptedDecryptionKey` of 24..512 characters and a 16-character initialization vector).
    let mut body = json!({
        "role": ROLE,
        "settings": settings(INPUT_FILE, "_masked"),
    });
    body["settings"]["inputs"][0]["decryptionSettings"] = json!({
        "decryptionMode": "AES_CTR",
        "encryptedDecryptionKey": ENCRYPTED_DECRYPTION_KEY,
        "initializationVector": INITIALIZATION_VECTOR,
    });
    let created = call(&router, "POST", "/2017-08-29/jobs", Some(body)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected CreateJob to answer 201, got {} with {}",
        created.status, created.body
    );
    let record = joined_by_request_id(case, &recorded(&engine), &created.request_id);

    for pointer in [
        "/requestParameters/settings/inputs/0/fileInput",
        "/responseElements/job/settings/inputs/0/fileInput",
        "/requestParameters/settings/inputs/0/decryptionSettings/encryptedDecryptionKey",
        "/responseElements/job/settings/inputs/0/decryptionSettings/encryptedDecryptionKey",
    ] {
        assert_eq!(
            record.pointer(pointer),
            Some(&json!(RECORDED_MASK)),
            "case {case:?}: expected {pointer} to be masked, got {record}"
        );
    }
    // Neither withheld value is anywhere in the record.
    for withheld in [INPUT_FILE, ENCRYPTED_DECRYPTION_KEY] {
        assert!(
            !record.to_string().contains(withheld),
            "case {case:?}: {withheld:?} must reach no record, got {record}"
        );
    }
    // A neighbouring member of the same settings graph IS recorded, so the mask is a
    // withholding of one member rather than a settings document nothing was written for.
    assert_eq!(
        (
            record.pointer("/requestParameters/settings/outputGroups/0/name"),
            record.pointer("/requestParameters/settings/inputs/0/decryptionSettings/decryptionMode"),
        ),
        (Some(&json!("File Group")), Some(&json!("AES_CTR"))),
        "case {case:?}: the settings a job was submitted with must otherwise be recorded, got \
         {record}"
    );
}
