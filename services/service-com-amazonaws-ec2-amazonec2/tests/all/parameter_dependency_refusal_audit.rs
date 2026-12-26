// SPDX-License-Identifier: CC0-1.0

//! What the account's event history says about a call this service refused for a parameter
//! DEPENDENCY — the half of that refusal a caller never sees on its own response.
//!
//! THE RULE: a refused control-plane call is recorded as a refusal OF THAT CALL, so the
//! record carries the fault class of the answer joined to the service's own error code
//! (`Client.InvalidParameterDependency` for a 4xx), the message the caller was answered with
//! character for character — including how the answering surface WRITES the member the
//! request gave, which is in square brackets on the volume create and bare on every other
//! surface of this service — and NO `responseElements`, there having been no response to
//! record. The sentence a caller matches and the sentence an auditor matches are therefore
//! one and the same text.
//!
//! The rows span what the rule generalises over rather than one recorded request: WHICH
//! surface answered (a volume create, an image import, a snapshot import — the operations
//! that take the key/encryption pair without a stored source to name, and the two ways this
//! service words the member), the FORM the key reference takes (a key id, a key ARN, an
//! alias), and HOW the request left the other member out (absent, or present and false). The
//! half of the rule that is not a refusal is a row too: the pair held TOGETHER is served, and
//! its record carries no error code at all and the response elements of the call.
//!
//! The records are read out of the shared log the recorder writes into
//! (`service_common::management_events::ManagementEventLog`, which is the store CloudTrail's
//! `LookupEvents` serves from) as the very JSON document that lookup reports; the
//! cross-service leg — the same records read back through `cloudtrail:LookupEvents` — is
//! `core/router/tests/all/ec2_management_events.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_common::management_events::ManagementEventLog;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, member};
use super::volume_lifecycle::{p, zone_name, REGION};

/// The code EC2 answers a parameter that was given without the parameter it depends on, and
/// the fault class a record joins to it for an answer the CALLER caused. Both are spelled out
/// here rather than imported from the service crate, so a wrong constant in the
/// implementation cannot make this suite pass.
const DEPENDENCY_CODE: &str = "InvalidParameterDependency";
const AUDITED_DEPENDENCY_CODE: &str = "Client.InvalidParameterDependency";

/// The two members under test, as `CreateVolumeRequest$KmsKeyId` ("If KmsKeyId is specified,
/// the encrypted state must be true") and the same pair on the import operations declare them.
const GIVEN_MEMBER: &str = "KmsKeyId";
const LEFT_OUT_MEMBER: &str = "Encrypted";

/// Three of the four forms a key reference takes ("key ID, key alias, key ARN, alias ARN"),
/// written out here so no row depends on the handler's own reading of one.
const A_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";
const AN_ALIAS: &str = "alias/aws/ebs";

/// EC2's whole sentence, with the member the request gave written as `given_as_named`.
fn dependency_sentence(given_as_named: &str) -> String {
    format!("The parameter {given_as_named} requires the parameter {LEFT_OUT_MEMBER} to be set.")
}

/// A key ARN of this endpoint's Region and account.
fn key_arn() -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/{A_KEY_ID}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The request id the CALLER was answered under, read out of the envelope it received: the
/// error envelope's `RequestID` or the success envelope's `requestId`.
fn answered_request_id(case: &str, body: &str) -> String {
    member(body, "RequestID")
        .or_else(|| member(body, "requestId"))
        .unwrap_or_else(|| panic!("case {case:?}: the response names no request: {body}"))
}

/// The one record of the call answered under `request_id`, as the JSON document a lookup over
/// event history reports.
fn record_of(case: &str, engine: &engine::InMemoryEngine, request_id: &str) -> Value {
    let state = engine.state::<ManagementEventLog>();
    let found: Vec<Value> = {
        let log = state.lock();
        log.iter()
            .filter(|event| event.request_id == request_id)
            .map(|event| event.to_cloudtrail_event_json())
            .collect()
    };
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record of the call answered under {request_id:?}, \
         got {found:?}"
    );
    found.into_iter().next().unwrap_or(Value::Null)
}

/// One surface under test: the operation, the parameters it needs BESIDE the pair, and how it
/// writes the member the request gave.
type Surface = (&'static str, Vec<(String, String)>, String);

/// The surfaces under test.
///
/// RECORDED: the volume create brackets that member, the imports name it bare — one fact per
/// surface, which is why it is a row of this table rather than a branch in the sentence.
fn surfaces() -> Vec<Surface> {
    vec![
        (
            "CreateVolume",
            vec![p("AvailabilityZone", zone_name(0)), p("Size", "8")],
            format!("[{GIVEN_MEMBER}]"),
        ),
        ("ImportImage", Vec::new(), GIVEN_MEMBER.to_string()),
        ("ImportSnapshot", Vec::new(), GIVEN_MEMBER.to_string()),
    ]
}

/// Everything the record of one refusal has to say, asserted against the answer the caller
/// itself received.
fn assert_audited_refusal(case: &str, record: &Value, action: &str, sentence: &str) {
    assert_eq!(
        record.get("eventSource"),
        Some(&json!(ec2::service::management_events::EVENT_SOURCE)),
        "case {case:?}: the record names the serving service, got {record}"
    );
    assert_eq!(
        record.get("eventName"),
        Some(&json!(action)),
        "case {case:?}: the record names the operation called, got {record}"
    );
    assert_eq!(
        record.get("errorCode"),
        Some(&json!(AUDITED_DEPENDENCY_CODE)),
        "case {case:?}: expected the audited code {AUDITED_DEPENDENCY_CODE:?}, got {record}"
    );
    assert_eq!(
        record.get("errorMessage"),
        Some(&json!(sentence)),
        "case {case:?}: expected the audited message {sentence:?}, got {record}"
    );
    // "No response elements": the key is absent, or JSON null, which is how a record with
    // nothing to report writes it.
    let response_elements = record.get("responseElements").unwrap_or(&Value::Null);
    assert!(
        response_elements.is_null(),
        "case {case:?}: a refused call has no response to record, got {record}"
    );
    assert_eq!(
        record.get("readOnly"),
        Some(&json!(false)),
        "case {case:?}: the refused call is a write, got {record}"
    );
}

fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// RULE: the refusal a caller reads is the refusal the account's event history records.
#[tokio::test]
async fn a_parameter_dependency_refusal_is_audited_with_the_sentence_its_caller_saw() {
    let (router, engine) = emulator();
    let key_arn = key_arn();

    for (action, beside, given_as_named) in surfaces() {
        let sentence = dependency_sentence(&given_as_named);
        for key in [A_KEY_ID, key_arn.as_str(), AN_ALIAS] {
            for (how, left_out) in [
                ("with the encryption member absent", None),
                ("with the encryption member false", Some("false")),
            ] {
                let case = format!("{action} naming the key {key:?} {how}");
                let mut params = beside.clone();
                params.push(p(GIVEN_MEMBER, key));
                if let Some(value) = left_out {
                    params.push(p(LEFT_OUT_MEMBER, value));
                }
                let (status, body) = call(&router, REGION, action, &params).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a parameter dependency is a 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    DEPENDENCY_CODE,
                    "case {case:?}: expected {DEPENDENCY_CODE}, got {body}"
                );
                let answered = error_message(&body);
                assert_eq!(
                    answered, sentence,
                    "case {case:?}: expected {sentence:?}, got {body}"
                );

                let request_id = answered_request_id(&case, &body);
                let record = record_of(&case, &engine, &request_id);
                assert_audited_refusal(&case, &record, action, &answered);
                assert_eq!(
                    record.get("requestID"),
                    Some(&json!(request_id)),
                    "case {case:?}: the record names the request the caller was answered \
                     under, got {record}"
                );
            }
        }
    }

    // Nothing was created by any of the refused calls, so no record of theirs reports a
    // resource either: the refusal is about the request.
    let (status, body) = call(&router, REGION, "DescribeVolumes", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeVolumes must answer 200, got {status} with {body}"
    );
    assert!(
        element(&body, "volumeId").is_none(),
        "a refused CreateVolume must leave no volume behind, got {body}"
    );
}

/// RULE, the other half: the error code and the empty response belong to the REFUSAL, so the
/// same operation with the pair held together is recorded as the served call it was — no
/// error code at all, and the response elements it answered with.
#[tokio::test]
async fn the_same_call_with_the_pair_held_together_is_audited_as_a_served_call() {
    let (router, engine) = emulator();
    let case = "the pair held together";

    let (status, body) = call(
        &router,
        REGION,
        "CreateVolume",
        &[
            p("AvailabilityZone", zone_name(0)),
            p("Size", "8"),
            p(GIVEN_MEMBER, A_KEY_ID),
            p(LEFT_OUT_MEMBER, "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the pair given together is served, got {status} with {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a volumeId, got {body}"));

    let request_id = answered_request_id(case, &body);
    let record = record_of(case, &engine, &request_id);
    assert_eq!(
        record.get("errorCode"),
        None,
        "case {case:?}: a served call carries no error code, got {record}"
    );
    assert_eq!(
        record.get("errorMessage"),
        None,
        "case {case:?}: a served call carries no error message, got {record}"
    );
    assert_eq!(
        record.pointer("/responseElements/volumeId"),
        Some(&json!(volume_id)),
        "case {case:?}: the record reports the volume the call answered, got {record}"
    );

    // The volume the served call minted is the one a later reader finds under that id.
    let (status, body) = call(
        &router,
        REGION,
        "DescribeVolumes",
        &[p("VolumeId.1", volume_id.clone())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeVolumes must answer 200, got {status} with {body}"
    );
    assert_eq!(
        element(&body, "volumeId").as_deref(),
        Some(volume_id.as_str()),
        "case {case:?}: the account holds {volume_id}, got {body}"
    );
    assert_eq!(
        element(&body, "kmsKeyId").as_deref(),
        Some(A_KEY_ID),
        "case {case:?}: the stored volume carries the key it was created under, got {body}"
    );
}
