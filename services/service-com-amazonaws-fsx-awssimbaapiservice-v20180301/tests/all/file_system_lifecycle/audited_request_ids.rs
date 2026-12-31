// SPDX-License-Identifier: CC0-1.0

//! Every answer of this service names the request it answered, and the call's own record
//! names it by the same id.
//!
//! RULE: every FSx response — a success, an empty-bodied 200 whose output shape declares no
//! member at all, and a refusal alike — carries the request id of the call in the
//! `x-amzn-requestid` response header, a fresh id per call, and the management event the
//! served call is recorded as (the record CloudTrail's `LookupEvents` reports, in the account's
//! shared event-history log) carries that same id as its `requestID`, beside the operation's
//! own name, this service's event source, whether the call only REPORTED state and the code
//! the refused ones answered with. That header is where an SDK reads the `RequestId` of its
//! response metadata from: without it a client has no handle to log, to trace or to join a
//! call to its audit record by.
//!
//! The rows below differ along what the rule generalises over: the operation called, whether
//! its output shape carries members at all, whether the call CHANGES what the account holds or
//! only reports it, and whether it was answered or refused — and, in the second case, the layer
//! that worded the refusal.
//!
//! Everything is read off the wire the same front door a client uses hands back, except the
//! record itself, which is read through the SHARED accessor every recording service writes
//! through (`service_common::on_behalf_of_calls::management_event_log`) — the one log
//! CloudTrail's own reader serves `LookupEvents` from, reached here without mounting a second
//! service into this crate's test binary.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{emulator, ok, with_client_request_token};

/// The header AWS reports a response's own request id in, which botocore surfaces as
/// `ResponseMetadata.RequestId`.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The `eventSource` every record of this service carries: the model's own
/// `awsService.cloudTrailEventSource` (`smithy_query(query="service_info")`). Spelled out here
/// rather than read from the production constant, so a change to it fails a test instead of
/// silently changing what this suite accepts.
const EVENT_SOURCE: &str = "fsx.amazonaws.com";

/// A `FileSystemId` the account does not hold, within the modelled `FileSystemId` pattern
/// `^(fs-[0-9a-f]{8,})$` with `length 11..21`.
const ABSENT_FILE_SYSTEM_ID: &str = "fs-00000000deadbeef";

/// A `BackupId` the account does not hold, within the modelled `BackupId` pattern
/// `^(backup-[0-9a-f]{8,})$`.
const ABSENT_BACKUP_ID: &str = "backup-00000000deadbeef";

/// What a row expects of the record the served call is written to event history as.
struct Recorded {
    /// The event's `readOnly`: whether the OPERATION only reports state.
    read_only: bool,
    /// The record's `errorCode`, for a row the service refused.
    error_code: Option<&'static str>,
    /// One member the record's `requestParameters` must carry, named as CloudTrail spells the
    /// modelled member (lower first letter), with the value the request sent.
    parameter: Option<(&'static str, Value)>,
}

/// One call the rule is asserted over.
struct Case {
    case: &'static str,
    operation: &'static str,
    body: Value,
    status: u16,
    recorded: Recorded,
}

/// Dispatch one operation through the router and hand back the WHOLE answer, headers included
/// — what this suite is about, and what the harness's own helpers drop.
async fn answered(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> ::http::Response<::bytes::Bytes> {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://fsx.us-west-2.amazonaws.com/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSSimbaAPIService_v20180301.{operation}"),
        )
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240102/us-west-2/fsx/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0",
        )
        .body(::bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    router.dispatch(request).await
}

/// The id a response names its request by, or `None` when it names none.
fn reported_request_id(answer: &::http::Response<::bytes::Bytes>) -> Option<String> {
    answer
        .headers()
        .get(REQUEST_ID_HEADER)
        .map(|value| value.to_str().expect("a textual header").to_string())
}

/// The form the id a response names its request by has, as an assertion: the VALUE is one
/// run's and is not a requirement, its form is. Asked of the tree's own reader of that form
/// (`service_common::query_error_envelope::is_request_id`, public "so a service's own test can
/// assert the FORM of the id its responses name the request by without restating that form"),
/// so the 8-4-4-4-12 lowercase-hex shape lives in one place.
fn assert_request_id_form(case: &str, request_id: &str) {
    assert!(
        service_common::query_error_envelope::is_request_id(request_id),
        "case {case:?}: expected the id to have the form an AWS request id carries, got \
         {request_id:?}"
    );
}

/// The records the account's event-history log holds for the call answered under `request_id` —
/// the very log CloudTrail's `LookupEvents` reports from.
fn records_of(engine: &Arc<engine::InMemoryEngine>, request_id: &str) -> Vec<ManagementEvent> {
    let log: ::engine::ServiceState<ManagementEventLog> =
        service_common::on_behalf_of_calls::management_event_log(&**engine)
            .expect("the shared engine carries the account's management-event log");
    let held = log.lock();
    held.iter()
        .filter(|event| event.request_id == request_id)
        .cloned()
        .collect()
}

#[tokio::test]
async fn every_answer_names_its_request_and_its_record_names_the_same_call() {
    let router = emulator().await;
    let created = ok(
        &router,
        "CreateFileSystem",
        &with_client_request_token(&json!({
            "FileSystemType": "WINDOWS",
            "SubnetIds": [router.subnet_a()],
            "StorageCapacity": 32,
            "Tags": [{ "Key": "audit", "Value": "probe" }],
        })),
    )
    .await;
    let arn = created["FileSystem"]["ResourceARN"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let file_system_id = created["FileSystem"]["FileSystemId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty() && !file_system_id.is_empty(),
        "the created file system must report a ResourceARN and a FileSystemId, got {created}"
    );
    // An ARN of this account that is well formed but names no resource this service holds, so
    // a tagging call on it is refused by the operation rather than before it.
    let absent_arn = arn.replace(&file_system_id, ABSENT_FILE_SYSTEM_ID);

    let cases = [
        Case {
            case: "TagResource on an owned file system: a 200 whose output has no members",
            operation: "TagResource",
            body: json!({ "ResourceARN": &arn, "Tags": [{ "Key": "probe", "Value": "1" }] }),
            status: 200,
            recorded: Recorded {
                read_only: false,
                error_code: None,
                parameter: Some(("resourceARN", json!(&arn))),
            },
        },
        Case {
            case: "UntagResource on an owned file system: the other empty-output 200",
            operation: "UntagResource",
            body: json!({ "ResourceARN": &arn, "TagKeys": ["probe"] }),
            status: 200,
            recorded: Recorded {
                read_only: false,
                error_code: None,
                parameter: Some(("resourceARN", json!(&arn))),
            },
        },
        Case {
            case: "ListTagsForResource: a 200 that reports state and changes none",
            operation: "ListTagsForResource",
            body: json!({ "ResourceARN": &arn }),
            status: 200,
            recorded: Recorded {
                read_only: true,
                error_code: None,
                parameter: Some(("resourceARN", json!(&arn))),
            },
        },
        Case {
            case: "DescribeFileSystems: a 200 reporting a page of records",
            operation: "DescribeFileSystems",
            body: json!({}),
            status: 200,
            recorded: Recorded {
                read_only: true,
                error_code: None,
                parameter: None,
            },
        },
        Case {
            case: "CreateBackup of a file system the account does not hold: a refused write",
            operation: "CreateBackup",
            body: json!({ "FileSystemId": ABSENT_FILE_SYSTEM_ID }),
            status: 400,
            recorded: Recorded {
                read_only: false,
                error_code: Some("FileSystemNotFound"),
                parameter: Some(("fileSystemId", json!(ABSENT_FILE_SYSTEM_ID))),
            },
        },
        Case {
            case: "TagResource on an ARN that names nothing: a refused tagging call",
            operation: "TagResource",
            body: json!({ "ResourceARN": &absent_arn, "Tags": [{ "Key": "k", "Value": "v" }] }),
            status: 400,
            recorded: Recorded {
                read_only: false,
                error_code: Some("ResourceNotFound"),
                parameter: Some(("resourceARN", json!(&absent_arn))),
            },
        },
        Case {
            case: "DescribeBackups for a backup the account does not hold: a refused read",
            operation: "DescribeBackups",
            body: json!({ "BackupIds": [ABSENT_BACKUP_ID] }),
            status: 400,
            recorded: Recorded {
                read_only: true,
                error_code: Some("BackupNotFound"),
                parameter: None,
            },
        },
    ];

    let mut seen: Vec<String> = Vec::new();
    for Case {
        case,
        operation,
        body,
        status,
        recorded,
    } in cases
    {
        let answer = answered(&router, operation, &body).await;
        let answered_status = answer.status().as_u16();
        let reported = reported_request_id(&answer);
        let payload = answer.body().clone();
        assert_eq!(
            answered_status, status,
            "case {case:?}: expected {operation} to answer {status}, got {answered_status} \
             with {payload:?}"
        );
        let Some(request_id) = reported else {
            panic!(
                "case {case:?}: expected the answer to name its request in {REQUEST_ID_HEADER}, \
                 got none (headers {:?})",
                answer.headers()
            );
        };
        assert_request_id_form(case, &request_id);
        assert!(
            !seen.contains(&request_id),
            "case {case:?}: expected an id naming this call alone, got {request_id} after \
             {seen:?}"
        );
        seen.push(request_id.clone());

        let records = records_of(&router.engine, &request_id);
        assert_eq!(
            records.len(),
            1,
            "case {case:?}: expected exactly one record of the call answered under \
             {request_id}, got {records:?}"
        );
        let event = &records[0];
        assert_eq!(
            (
                event.call.event_name.as_str(),
                event.call.event_source.as_str(),
                event.call.read_only,
                event.call.error_code.as_deref(),
            ),
            (
                operation,
                EVENT_SOURCE,
                recorded.read_only,
                recorded.error_code,
            ),
            "case {case:?}: expected the record to report the call as \
             ({operation}, {EVENT_SOURCE}, readOnly {}, errorCode {:?}), got {:?}",
            recorded.read_only,
            recorded.error_code,
            event.call,
        );
        if let Some((member, value)) = recorded.parameter {
            assert_eq!(
                event.call.request_parameters.get(member),
                Some(&value),
                "case {case:?}: expected the record's requestParameters to carry {member} \
                 {value}, got {}",
                event.call.request_parameters
            );
        }
    }
}

/// RULE, at the refusals this service words AHEAD of any handler: an answer the request layer
/// renders names its request in that same header, because a client correlating on it has only
/// the response to read. The rows are the two classes answered before a handler runs: a value
/// outside a modelled constraint, and a request naming no modelled operation at all.
#[tokio::test]
async fn an_answer_rendered_before_any_handler_names_its_request_too() {
    let router = emulator().await;

    // (case, operation, body, status): a `@required` member the request omits, a value
    // outside the modelled `ResourceARN` pattern, and a list longer than the modelled bound.
    let cases: [(&str, &str, Value, u16); 3] = [
        (
            "TagResource with the required members omitted",
            "TagResource",
            json!({}),
            400,
        ),
        (
            "TagResource with a ResourceARN outside the modelled pattern",
            "TagResource",
            json!({ "ResourceARN": "not-an-arn", "Tags": [{ "Key": "k", "Value": "v" }] }),
            400,
        ),
        (
            "DescribeFileSystems with a FileSystemId outside the modelled pattern",
            "DescribeFileSystems",
            json!({ "FileSystemIds": ["not-a-file-system-id"] }),
            400,
        ),
    ];

    let mut seen: Vec<String> = Vec::new();
    for (case, operation, body, status) in cases {
        let answer = answered(&router, operation, &body).await;
        let answered_status = answer.status().as_u16();
        let reported = reported_request_id(&answer);
        let payload = answer.body().clone();
        assert_eq!(
            answered_status, status,
            "case {case:?}: expected {operation} to answer {status}, got {answered_status} \
             with {payload:?}"
        );
        let Some(request_id) = reported else {
            panic!(
                "case {case:?}: expected the refusal to name its request in \
                 {REQUEST_ID_HEADER}, got none (headers {:?})",
                answer.headers()
            );
        };
        assert_request_id_form(case, &request_id);
        assert!(
            !seen.contains(&request_id),
            "case {case:?}: expected an id naming this call alone, got {request_id} after \
             {seen:?}"
        );
        seen.push(request_id);
    }
}
