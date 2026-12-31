// SPDX-License-Identifier: CC0-1.0

//! The request each response of this service names, and the audit record of the call that
//! answered it.
//!
//! RULE: every response this service sends carries the request id in the response header AWS
//! reports it in (`x-amzn-RequestId`), freshly minted per call — a success, a modelled error and
//! a refusal no operation produced alike — and every call this front door SERVES is a management
//! event of `acm-pca.amazonaws.com` in the account's event history, carrying that very id as its
//! `requestID`, the Region the call was signed for, `readOnly` true for an operation that reports
//! state and false for one that changes it, the parameters the call was dispatched with, and —
//! for a refused call — the error code and the sentence its caller was answered with.
//!
//! The id is a property of the RESPONSE and not of any modelled shape: no output or error shape
//! of this model declares it, so nothing a handler returns can carry it, and a client reads it
//! off the response (`ResponseMetadata.RequestId` in an SDK) to name the call in a support case
//! or to find the audit record of it.
//!
//! Every case below is driven over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: ACMPrivateCA.<Operation>`) through the harness in
//! [`super::private_ca_lifecycle`], whose one shared engine is where this service writes a record
//! and CloudTrail reads it.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::service::management_events::EVENT_SOURCE;
use service_com_amazonaws_acmpca_acmprivateca::state::CA_NOT_FOUND_MESSAGE;
use service_common::management_events::ManagementEvent;
use service_common::on_behalf_of_calls::management_event_log;
// The FORM of a request id is the shared statement of it, so this suite asserts the id its
// responses carry without restating that form.
use service_common::query_error_envelope::is_request_id;

use crate::private_ca_lifecycle::{blob, root_ca_request, string, Emulator, ACCOUNT, REGION};

/// The response header AWS reports a request id in. Spelled in lower case because that is how
/// HTTP header names compare.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// A well-formed ARN of this service that names no private CA the account holds: the issuance
/// every case below refuses is refused for the absent authority rather than for its own values.
fn absent_ca_arn() -> String {
    format!(
        "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
         9b1a1d1a-2c5e-4a7f-8d31-6c9a4f2e5b70"
    )
}

/// An `IssueCertificate` body naming `arn`, carrying every member the model requires.
fn issuance_for(arn: &str) -> Value {
    json!({
        "CertificateAuthorityArn": arn,
        "Csr": blob("a certification request"),
        "SigningAlgorithm": "SHA256WITHRSA",
        "Validity": {"Type": "DAYS", "Value": 30},
    })
}

/// What one call answered: its status, the request it named, and its body.
struct Answered {
    status: u16,
    request_id: String,
    body: Value,
}

/// Call the operation `X-Amz-Target` names and answer what the caller sees — including the
/// header the response names its request in, which the harness's own `call` does not report.
async fn dispatch(emulator: &Emulator, target: &str, body: &Value) -> Answered {
    let host = format!("acm-pca.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("host", &host)
        .header("x-amz-target", target)
        .header(
            "authorization",
            crate::private_ca_lifecycle::AUTHORIZATION,
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the request builds");

    let response = emulator.router().dispatch(request).await;
    let status = response.status().as_u16();
    let request_id = response
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    Answered {
        status,
        request_id,
        body,
    }
}

/// Call one modelled operation of this service.
async fn call(emulator: &Emulator, operation: &str, body: &Value) -> Answered {
    dispatch(emulator, &format!("ACMPrivateCA.{operation}"), body).await
}

/// The record documents the account's event history holds, newest last, as CloudTrail reports
/// each one.
fn records(emulator: &Emulator) -> Vec<Value> {
    let log =
        management_event_log(emulator.engine()).expect("the account's management-event log");
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The ONE record naming request `request_id` — the join a client holding a response makes.
fn joined_by_request_id(case: &str, records: &[Value], request_id: &str) -> Value {
    let found: Vec<&Value> = records
        .iter()
        .filter(|record| record.get("requestID") == Some(&json!(request_id)))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {found:?}"
    );
    found[0].clone()
}

/// One row of the record table below: the call that was served, the response its caller got,
/// and what the record of it must say.
struct RecordedCase<'a> {
    /// What this row is, as every assertion names it.
    case: &'a str,
    /// What the caller was answered, which is where the id the record is found by comes from.
    answered: &'a Answered,
    /// The `eventName` CloudTrail reports the call under.
    event_name: &'a str,
    /// The operation's own semantics, which is the event's `readOnly`.
    read_only: bool,
    /// The parameters the call was dispatched with, as the record reports them.
    parameters: Value,
    /// What the call ANSWERED, as the record reports it: `Null` for a read, for a refused call
    /// and for a write whose output declares no member.
    response_elements: Value,
    /// The ARN of the private CA the record names in its `resources`, and `None` for a record
    /// that names none.
    resource: Option<String>,
    /// The `errorCode` and `errorMessage` the record carries, and `None` for a call that did
    /// not fail.
    failure: Option<(&'a str, &'a str)>,
}

/// RULE: every response names the request it answered in the protocol's request-id header, as a
/// lowercase 36-character UUID — whatever the response is.
///
/// The cases span the classes of answer this service can send: a listing's success, a create's
/// success, a read of what that create made, a modelled error a handler raised, a refusal a
/// modelled constraint owes (answered before any handler ran), and a failure NO operation
/// produced (a target the model does not name), which is rendered by the definition rather than
/// by an operation.
#[tokio::test]
async fn every_response_names_the_request_it_answers() {
    let emulator = Emulator::new();
    let created = call(
        &emulator,
        "CreateCertificateAuthority",
        &root_ca_request("named-request-ca"),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case setup: expected the CA to be created, got {} with {}",
        created.status, created.body
    );
    let arn = string(&created.body, "CertificateAuthorityArn", "setup");

    // (case, the target called, the body, the status expected)
    let cases: [(&str, &str, Value, u16); 6] = [
        (
            "a listing's success",
            "ACMPrivateCA.ListCertificateAuthorities",
            json!({}),
            200,
        ),
        (
            "a read's success",
            "ACMPrivateCA.DescribeCertificateAuthority",
            json!({"CertificateAuthorityArn": arn}),
            200,
        ),
        (
            "another create's success",
            "ACMPrivateCA.CreateCertificateAuthority",
            root_ca_request("named-request-second-ca"),
            200,
        ),
        (
            "a modelled error a handler raised",
            "ACMPrivateCA.IssueCertificate",
            issuance_for(&absent_ca_arn()),
            400,
        ),
        (
            "a refusal a modelled constraint owes",
            "ACMPrivateCA.IssueCertificate",
            json!({}),
            400,
        ),
        (
            "a failure no operation produced",
            "ACMPrivateCA.NoSuchOperation",
            json!({}),
            501,
        ),
    ];

    let mut seen: BTreeSet<String> = BTreeSet::new();
    seen.insert(created.request_id.clone());
    assert!(
        is_request_id(&created.request_id),
        "case \"the create in setup\": expected a lowercase UUID in {REQUEST_ID_HEADER}, got {:?}",
        created.request_id
    );
    for (case, target, body, expected_status) in cases {
        let answered = dispatch(&emulator, target, &body).await;
        assert_eq!(
            answered.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} with {}",
            answered.status, answered.body
        );
        assert!(
            is_request_id(&answered.request_id),
            "case {case:?}: expected a lowercase UUID in {REQUEST_ID_HEADER}, got {:?}",
            answered.request_id
        );
        assert!(
            seen.insert(answered.request_id.clone()),
            "case {case:?}: expected an id no other response carried, got {:?}",
            answered.request_id
        );
    }

    // The refusal of the absent authority is the answer a client most needs to name, so its
    // wording is pinned beside the header: the id is added to the response and nothing else
    // about it changes.
    let refused = call(&emulator, "IssueCertificate", &issuance_for(&absent_ca_arn())).await;
    assert_eq!(
        refused.body["message"].as_str().unwrap_or_default(),
        CA_NOT_FOUND_MESSAGE,
        "case \"a modelled error a handler raised\": expected the body the renderer wrote, got {}",
        refused.body
    );
}

/// RULE: the id is minted PER CALL, so two calls — the same operation with the same input
/// included — are never answered under the same id. A client that could not tell two calls apart
/// by id could not correlate either of them.
#[tokio::test]
async fn two_identical_calls_are_answered_under_different_ids() {
    let emulator = Emulator::new();
    // (case, the operation, the body) — one read and one refusal, each called twice with the
    // very same input.
    let cases: [(&str, &str, Value); 3] = [
        ("a listing", "ListCertificateAuthorities", json!({})),
        (
            "a refusal a handler answered",
            "IssueCertificate",
            issuance_for(&absent_ca_arn()),
        ),
        (
            "a refusal a modelled constraint owes",
            "IssueCertificate",
            json!({}),
        ),
    ];
    for (case, operation, body) in cases {
        let first = call(&emulator, operation, &body).await;
        let again = call(&emulator, operation, &body).await;
        assert!(
            is_request_id(&first.request_id) && is_request_id(&again.request_id),
            "case {case:?}: expected a lowercase UUID on both answers, got {:?} and {:?}",
            first.request_id,
            again.request_id
        );
        assert_ne!(
            first.request_id, again.request_id,
            "case {case:?}: expected a freshly minted id per call, got {:?} twice",
            first.request_id
        );
    }
}

/// RULE: a call this service serves is a management event of the account, recorded under the id
/// the CALLER was answered with, so a client holding a response finds the record of that very
/// call — with `readOnly` true for an operation that reports state and false for one that changes
/// it, the parameters it was dispatched with, what a write answered, and the private CA it acted
/// on. A REFUSED call is recorded too, and as fully: the fault shape's own name, the sentence the
/// caller read, and the parameters the call was dispatched with. The one class of call whose
/// record carries no parameters at all is the one that SUBMITS certificate material, which event
/// history holds no copy of.
#[tokio::test]
async fn a_served_call_is_recorded_under_the_id_its_caller_was_answered_with() {
    let emulator = Emulator::new();

    let created = call(
        &emulator,
        "CreateCertificateAuthority",
        &root_ca_request("audited-ca"),
    )
    .await;
    let arn = string(&created.body, "CertificateAuthorityArn", "the create");
    let described = call(
        &emulator,
        "DescribeCertificateAuthority",
        &json!({"CertificateAuthorityArn": arn}),
    )
    .await;
    let listed = call(&emulator, "ListCertificateAuthorities", &json!({})).await;
    let tagged = call(
        &emulator,
        "TagCertificateAuthority",
        &json!({"CertificateAuthorityArn": arn, "Tags": [{"Key": "owner", "Value": "audit"}]}),
    )
    .await;
    let absent = absent_ca_arn();
    let refused = call(&emulator, "IssueCertificate", &issuance_for(&absent)).await;
    let described_absent = call(
        &emulator,
        "DescribeCertificateAuthority",
        &json!({"CertificateAuthorityArn": absent}),
    )
    .await;

    for (case, answered, expected_status) in [
        ("the create", &created, 200),
        ("the describe", &described, 200),
        ("the listing", &listed, 200),
        ("the tag write", &tagged, 200),
        ("the issuance of an absent CA", &refused, 400),
        ("the describe of an absent CA", &described_absent, 400),
    ] {
        assert_eq!(
            answered.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} with {}",
            answered.status, answered.body
        );
    }

    let history = records(&emulator);
    let rows: [RecordedCase<'_>; 6] = [
        RecordedCase {
            case: "the create",
            answered: &created,
            event_name: "CreateCertificateAuthority",
            read_only: false,
            // The record names each member as CloudTrail spells it, at every depth: the
            // modelled name with a lower-case first letter.
            parameters: json!({
                "certificateAuthorityConfiguration": {
                    "keyAlgorithm": "RSA_2048",
                    "signingAlgorithm": "SHA256WITHRSA",
                    "subject": {"commonName": "audited-ca"},
                },
                "certificateAuthorityType": "ROOT",
            }),
            // What the create answered, which is the CA it minted — the same ARN its caller
            // read, under the name a record spells it with.
            response_elements: json!({"certificateAuthorityArn": arn}),
            resource: Some(arn.clone()),
            failure: None,
        },
        RecordedCase {
            case: "the describe",
            answered: &described,
            event_name: "DescribeCertificateAuthority",
            read_only: true,
            parameters: json!({"certificateAuthorityArn": arn}),
            // CloudTrail records a READ with a null `responseElements`.
            response_elements: Value::Null,
            resource: Some(arn.clone()),
            failure: None,
        },
        RecordedCase {
            case: "the listing",
            answered: &listed,
            event_name: "ListCertificateAuthorities",
            read_only: true,
            parameters: json!({}),
            response_elements: Value::Null,
            // A listing addresses no one CA, so its record names no resource.
            resource: None,
            failure: None,
        },
        RecordedCase {
            case: "the tag write",
            answered: &tagged,
            event_name: "TagCertificateAuthority",
            read_only: false,
            parameters: json!({
                "certificateAuthorityArn": arn,
                "tags": [{"key": "owner", "value": "audit"}],
            }),
            // A write whose output declares no member (`TagCertificateAuthority` answers `Unit`)
            // answered nothing to report.
            response_elements: Value::Null,
            resource: Some(arn.clone()),
            failure: None,
        },
        RecordedCase {
            case: "the issuance of an absent CA",
            answered: &refused,
            event_name: "IssueCertificate",
            read_only: false,
            // An issuance SUBMITS a certification request, and event history holds no copy of
            // the material a call submitted — so its record carries no parameters, while still
            // naming the private CA the call was about.
            parameters: Value::Null,
            response_elements: Value::Null,
            resource: Some(absent.clone()),
            // The fault SHAPE's own name and the sentence the caller read.
            failure: Some(("ResourceNotFoundException", CA_NOT_FOUND_MESSAGE)),
        },
        RecordedCase {
            case: "the describe of an absent CA",
            answered: &described_absent,
            event_name: "DescribeCertificateAuthority",
            read_only: true,
            // A refusal the operation answered is a DISPATCHED call, so its record carries the
            // parameters it was dispatched with and names the CA the request addressed.
            parameters: json!({"certificateAuthorityArn": absent}),
            response_elements: Value::Null,
            resource: Some(absent.clone()),
            failure: Some(("ResourceNotFoundException", CA_NOT_FOUND_MESSAGE)),
        },
    ];
    for RecordedCase {
        case,
        answered,
        event_name,
        read_only,
        parameters,
        response_elements,
        resource,
        failure,
    } in rows
    {
        let record = joined_by_request_id(case, &history, &answered.request_id);
        assert_eq!(
            (
                record.get("eventName"),
                record.get("eventSource"),
                record.get("awsRegion"),
                record.get("readOnly"),
                record.get("managementEvent"),
                record.get("errorCode").and_then(Value::as_str),
                record.get("errorMessage").and_then(Value::as_str),
                record.get("requestParameters"),
            ),
            (
                Some(&json!(event_name)),
                Some(&json!(EVENT_SOURCE)),
                Some(&json!(REGION)),
                Some(&json!(read_only)),
                Some(&json!(true)),
                failure.map(|(code, _)| code),
                failure.map(|(_, message)| message),
                Some(&parameters),
            ),
            "case {case:?}: expected the served call's own record, got {record}"
        );
        // CloudTrail records a READ with a null `responseElements`; a write carries what it
        // answered, which is what a reader auditing the change needs. A failed call answered
        // none.
        let answered_with = record
            .get("responseElements")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            answered_with, response_elements,
            "case {case:?}: expected the elements of a {} call, got {record}",
            if read_only { "reporting" } else { "mutating" }
        );
        // What a write answered is the very answer its caller read: the create's record names
        // the CA the caller was handed back.
        if event_name == "CreateCertificateAuthority" {
            assert_eq!(
                answered_with.get("certificateAuthorityArn").and_then(Value::as_str),
                answered.body.get("CertificateAuthorityArn").and_then(Value::as_str),
                "case {case:?}: expected the record to carry the answer its caller read, got \
                 {record}"
            );
        }
        // The private CA the call acted on, so a lookup by `ResourceName` over its ARN reports
        // the calls made on it. The create carries no ARN in its request, so its record names
        // what the create ANSWERED.
        let named: Option<String> = record
            .get("resources")
            .and_then(Value::as_array)
            .and_then(|resources| resources.first())
            .and_then(|resource| resource.get("ARN"))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        assert_eq!(
            named, resource,
            "case {case:?}: expected the record to name the CA the call acted on, got {record}"
        );
    }
}

/// RULE: a call refused BEFORE it was dispatched is not recorded as a call the API served: a
/// request a modelled constraint refuses reached no operation, so event history holds no record
/// of it — while the response still names its request, so the caller can name the attempt.
#[tokio::test]
async fn a_request_refused_before_dispatch_leaves_no_record_but_still_names_its_request() {
    let emulator = Emulator::new();
    // (case, the operation, the body a modelled constraint refuses)
    let cases: [(&str, &str, Value); 3] = [
        ("every required member absent", "IssueCertificate", json!({})),
        (
            "the CA's ARN absent",
            "DescribeCertificateAuthority",
            json!({}),
        ),
        (
            "an ARN shorter than the modelled minimum",
            "ListTags",
            json!({"CertificateAuthorityArn": "arn"}),
        ),
    ];
    for (case, operation, body) in cases {
        let refused = call(&emulator, operation, &body).await;
        assert_eq!(
            (
                refused.status,
                refused.body["__type"].as_str().unwrap_or_default(),
            ),
            (400, "ValidationException"),
            "case {case:?}: expected the request-validation refusal, got {} with {}",
            refused.status,
            refused.body
        );
        assert!(
            is_request_id(&refused.request_id),
            "case {case:?}: expected a lowercase UUID in {REQUEST_ID_HEADER}, got {:?}",
            refused.request_id
        );
        let named: Vec<Value> = records(&emulator)
            .into_iter()
            .filter(|record| record.get("requestID") == Some(&json!(refused.request_id)))
            .collect();
        assert!(
            named.is_empty(),
            "case {case:?}: expected no record of a request that reached no operation, got \
             {named:?}"
        );
    }
}
