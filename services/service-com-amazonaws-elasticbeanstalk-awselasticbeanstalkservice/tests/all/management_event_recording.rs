// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for Elastic Beanstalk, and which the account's CloudTrail
//! republishes onto the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `elasticbeanstalk.amazonaws.com` here — recorded in the
//! account's event history whether or not a trail exists, a call the service served and a
//! call its handler refused alike, each carrying the operation's modelled name, the Region
//! the call was signed for, the account it was served for, the operation's own `readOnly`,
//! the parameters it was dispatched with under CloudTrail's lower-first-letter spelling of
//! the model, what a mutating call answered, the id the CALLER was answered under, and, for
//! a refusal, the name of the fault it was answered with and that refusal's own sentence.
//! WHICH name a record carries for each class of refusal is the
//! `recorded_refusal_fault_names` suite's rule; the rows here carry it per case. That record is
//! the `detail` of the event the fan-out publishes, so what a rule written over this
//! service's control plane receives is exactly what a lookup reports.
//!
//! The rows span what the rule generalises over: which operation was called (a create, a
//! read of what the account holds, a listing that names no resource at all, a change, a
//! delete, and the two operations whose request names a KIND of environment information,
//! served through the layer that stands in front of the framework's constraint walk), the
//! two outcomes a call can have, and the two kinds of call — one that only REPORTS what the
//! account holds and one that CHANGES it.
//!
//! Every call goes over the wire through the shared harness exactly as a client's would, and
//! the records are read back out of the SHARED log in the engine the service was mounted on:
//! the one store CloudTrail's `LookupEvents` reports and the one the fan-out is built from.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::harness::{Answer, Emulator, TEST_REGION};
use crate::lifecycle::account;

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test (the model's own
/// `awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "elasticbeanstalk.amazonaws.com";

/// The application every row below addresses.
const APPLICATION: &str = "audited-application";

/// An environment name no call of this suite creates, for the rows whose call the handler
/// refuses for the environment it names.
const GHOST_ENVIRONMENT: &str = "audited-ghost";

/// Every record the shared log holds, oldest first.
fn recorded(aws: &Emulator) -> Vec<ManagementEvent> {
    let log = aws.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    /// The `Action` the call names, which is the record's `eventName`.
    action: &'static str,
    params: Vec<(&'static str, String)>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs its `responseElements` must hold; empty for a call whose
    /// record carries none — a read, or a call that was refused.
    response: Vec<(&'static str, Value)>,
}

/// The id the response itself names the request by, as a client reads it: a success states
/// it in `ResponseMetadata`, a failure in the `<RequestId>` of the error envelope.
fn answered_request_id(answer: &Answer, case: &str) -> String {
    let path = if answer.status < 300 {
        "ResponseMetadata/RequestId"
    } else {
        "RequestId"
    };
    answer.expect(path, case).to_string()
}

/// Drive one row, assert the caller's own answer, and hand back the ONE record the call
/// appended to the account's log together with the id the caller was answered under.
async fn served(aws: &Emulator, row: &Audited) -> (Value, String) {
    let before = recorded(aws).len();
    let params: Vec<(&str, &str)> = row
        .params
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let answer = aws.call(row.action, &params).await;
    assert_eq!(
        answer.status, row.status,
        "case {:?}: expected HTTP {}, got {} with body {}",
        row.case, row.status, answer.status, answer.body
    );
    let after = recorded(aws);
    assert_eq!(
        after.len(),
        before + 1,
        "case {:?}: expected the served call to append exactly one management event, got {} \
         new record(s)",
        row.case,
        after.len() - before
    );
    let record = after
        .last()
        .expect("the log holds the record just appended")
        .to_cloudtrail_event_json();
    (record, answered_request_id(&answer, row.case))
}

/// Hold one record to everything the rule says it carries.
fn assert_recorded(row: &Audited, record: &Value, answered_as: &str) {
    let case = row.case;
    for (member, expected) in [
        ("eventSource", json!(EVENT_SOURCE)),
        ("eventName", json!(row.action)),
        ("awsRegion", json!(TEST_REGION)),
        ("recipientAccountId", json!(account())),
        ("readOnly", json!(row.read_only)),
        ("eventCategory", json!("Management")),
        ("requestID", json!(answered_as)),
    ] {
        assert_eq!(
            record[member], expected,
            "case {case:?}: expected {member} {expected}, got {record}"
        );
    }
    match row.error_code {
        Some(code) => assert_eq!(
            record["errorCode"],
            json!(code),
            "case {case:?}: expected errorCode {code:?}, got {record}"
        ),
        None => {
            let code = record.get("errorCode").unwrap_or(&Value::Null);
            assert!(
                code.is_null(),
                "case {case:?}: expected no errorCode on a served call, got {record}"
            );
        }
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
    for (pointer, expected) in &row.response {
        let found = record["responseElements"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected responseElements{pointer} {expected}, got {record}"
        );
    }
}

/// One row's parameters, owned so a table can mix literals with values built per run.
fn owned(params: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    params
        .iter()
        .map(|(name, value)| (*name, (*value).to_string()))
        .collect()
}

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `elasticbeanstalk.amazonaws.com` in the account's event history,
/// carrying the operation's name, the Region and the account the call was served for, the
/// operation's own `readOnly`, the parameters it was dispatched with, what a mutating call
/// answered, the id the caller was answered under and, for a refusal, the name of the fault it
/// was answered with and that refusal's own sentence.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let aws = Emulator::new();

    let rows = vec![
        Audited {
            case: "a create the service served",
            action: "CreateApplication",
            params: owned(&[
                ("ApplicationName", APPLICATION),
                ("Description", "the audited one"),
            ]),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![
                ("/applicationName", json!(APPLICATION)),
                ("/description", json!("the audited one")),
            ],
            response: vec![("/application/applicationName", json!(APPLICATION))],
        },
        Audited {
            case: "a create of a name the account already holds, which the handler refused",
            action: "CreateApplication",
            params: owned(&[("ApplicationName", APPLICATION)]),
            status: 400,
            read_only: false,
            error_code: Some("InvalidParameterValueException"),
            parameters: vec![("/applicationName", json!(APPLICATION))],
            response: Vec::new(),
        },
        Audited {
            case: "a read of what the account holds",
            action: "DescribeApplications",
            params: Vec::new(),
            status: 200,
            read_only: true,
            error_code: None,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Audited {
            case: "a listing that names no resource at all",
            action: "ListAvailableSolutionStacks",
            params: Vec::new(),
            status: 200,
            read_only: true,
            error_code: None,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Audited {
            case: "a change of the application the create made",
            action: "UpdateApplication",
            params: owned(&[
                ("ApplicationName", APPLICATION),
                ("Description", "audited once more"),
            ]),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/description", json!("audited once more"))],
            response: vec![("/application/description", json!("audited once more"))],
        },
        Audited {
            case: "an environment-information request the handler refused",
            action: "RequestEnvironmentInfo",
            params: owned(&[
                ("EnvironmentName", GHOST_ENVIRONMENT),
                // A value OUTSIDE the modelled value set, so the request is served through
                // the layer that stands in front of the framework's constraint walk and the
                // handler's own refusal is what answers it.
                ("InfoType", "logs"),
            ]),
            status: 400,
            read_only: false,
            error_code: Some("InvalidParameterValueException"),
            parameters: vec![
                ("/environmentName", json!(GHOST_ENVIRONMENT)),
                ("/infoType", json!("logs")),
            ],
            response: Vec::new(),
        },
        Audited {
            case: "an environment-information retrieve, which only reports",
            action: "RetrieveEnvironmentInfo",
            params: owned(&[
                ("EnvironmentName", GHOST_ENVIRONMENT),
                ("InfoType", "tail"),
            ]),
            status: 400,
            read_only: true,
            error_code: Some("InvalidParameterValueException"),
            parameters: vec![("/environmentName", json!(GHOST_ENVIRONMENT))],
            response: Vec::new(),
        },
        Audited {
            case: "a delete",
            action: "DeleteApplication",
            params: owned(&[("ApplicationName", APPLICATION)]),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/applicationName", json!(APPLICATION))],
            response: Vec::new(),
        },
    ];

    for row in &rows {
        let (record, answered_as) = served(&aws, row).await;
        assert_recorded(row, &record, &answered_as);
    }
}

/// RULE: a refusal of a fault this service's MODEL declares records the very sentence the caller
/// was answered with, so a reader of event history and the client that made the call see one
/// failure. (A fault of the shared request framework, which is no shape of this API, records the
/// fixed text instead; both halves are the `recorded_refusal_fault_names` suite's rule.)
#[tokio::test]
async fn a_refused_call_records_the_sentence_the_caller_was_answered_with() {
    let aws = Emulator::new();
    let created = aws
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the create must succeed, got {} with {}",
        created.status, created.body
    );
    // A tag read of an application ARN this account holds nothing for, which is refused with
    // this model's own `ResourceNotFoundException`.
    let refused = aws
        .call(
            "ListTagsForResource",
            &[(
                "ResourceArn",
                &format!(
                    "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:application/never-created",
                    account()
                ),
            )],
        )
        .await;
    assert_eq!(
        refused.status, 400,
        "setup: the tag read must be refused, got {} with {}",
        refused.status, refused.body
    );

    let record = recorded(&aws)
        .last()
        .expect("the refused call appended a record")
        .to_cloudtrail_event_json();
    assert_eq!(
        record["errorMessage"],
        json!(refused.error_message()),
        "expected the record to carry the caller's own sentence, got {record}"
    );
}
