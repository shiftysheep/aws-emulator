// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for Amazon Managed Service for Prometheus.
//!
//! RULE: a service records every control-plane call it serves as a management event of its
//! own event source, whatever that call answered — a call it served and a call its handler
//! refused are both events of the account, each carrying the operation's own modelled
//! `readOnly`, the parameters the call was dispatched with, the Region and account it was
//! served for, the access-key id the REQUEST presented, the error code and message the caller
//! was answered with, and the `requestID` that very response named. A blob member rides this
//! API's document as base64 text, so that text is what its record carries — a reader of event
//! history decodes it to read the document the call was made with. What a MUTATING call
//! answered is the record's `responseElements`; a call that only reported state, one that
//! failed, and one whose output declares no member answer nothing to report, and their
//! records carry none.
//!
//! The rows span what the rule generalises over: which operation was called (a create whose
//! answer names the new resource, a create whose answer is only a status, a read of one
//! resource, a listing, a rename that answers nothing), both outcomes a call can have, both
//! values of the modelled `readOnly`, and the one operation this service serves off its own
//! input binding (`ListScrapers`) beside the ones the framework's own walk serves.
//!
//! Every call goes over the wire as a client's would, and the records are read back out of
//! the SHARED log in the engine: the one store CloudTrail's `LookupEvents` reports. Nothing
//! is written to disk.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use service_com_amazonaws_amp_amazonprometheusservice::state::{
    DEFINITION_STATUS_CREATING, STATUS_CREATING,
};

use crate::alert_manager_definition::{block_scalar, create as create_definition};
use crate::workspace_lifecycle::{text, Amp};

/// The Region every call here is signed for, and so the Region every record belongs to.
const REGION: &str = "eu-west-2";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "aps.amazonaws.com";

/// The `eventCategory` of a management (control-plane) event — the category event history
/// serves. Spelled here independently of the crate under test.
const EVENT_CATEGORY: &str = "Management";

/// The access-key id every request this harness signs presents (the `Credential=` of the
/// `Authorization` header `crate::workspace_lifecycle::Amp::call` builds). A record has to
/// attribute the call to the key the REQUEST carried.
const PRESENTED_AKID: &str = "AKIDEXAMPLE";

/// The header a response names the request it answers in, which is the id the record of that
/// very call carries — the join a client holding a response makes into event history.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// A workspace id this account holds no workspace for, for the row whose authorized call the
/// HANDLER refuses. Satisfies `WorkspaceId`'s modelled pattern, so the refusal is the
/// handler's and not the framework's.
const ABSENT_WORKSPACE: &str = "ws-00000000-0000-4000-8000-000000000000";

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    /// The `eventName`: the modelled operation the call was made to.
    event_name: &'static str,
    /// The id the response named its request by, which the record must name too.
    request_id: String,
    /// The event's `readOnly`: the operation's own modelled property, whatever the call
    /// answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// The `errorMessage` the record must carry — the sentence the caller was answered with,
    /// read off that very response rather than written here.
    error_message: Option<String>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs the record's `responseElements` must hold. EMPTY means the
    /// reported event must carry no response data at all: the member is null, which is how a
    /// reader tells "this call answered nothing" from "this call answered data".
    answered: Vec<(&'static str, Value)>,
}

/// Every record the shared log holds, newest last.
fn recorded(amp: &Amp) -> Vec<ManagementEvent> {
    let log = amp.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// The id the response named its request by — the value a client correlates with.
fn request_id(case: &str, reply: &crate::workspace_lifecycle::Reply) -> String {
    reply
        .header(REQUEST_ID_HEADER)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the response must name the request it answers: {reply:?}")
        })
        .to_string()
}

/// The ONE record naming request `request_id`.
fn joined_by_request_id<'a>(
    case: &str,
    records: &'a [ManagementEvent],
    request_id: &str,
) -> &'a ManagementEvent {
    let found: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.request_id == request_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got \
         {} among {} records",
        found.len(),
        records.len()
    );
    found[0]
}

/// Drive the rows, then assert every one of them against the log the calls left.
///
/// One suite rather than one per row because the rows share a workspace: each call is made
/// on the SAME service on the SAME engine, which is also what proves that the records of
/// several calls are distinguishable by the id each caller was answered under.
#[tokio::test]
async fn every_served_and_refused_call_is_recorded_in_event_history() {
    let amp = Amp::new();
    let mut rows: Vec<Audited> = Vec::new();

    // A create whose answer names the resource it made: the workspace id a client has to
    // read out of event history, and the status it was handed back.
    let created = amp
        .call(
            "POST",
            "/workspaces",
            REGION,
            &json!({ "alias": "audited-create" }).to_string(),
        )
        .await;
    assert_eq!(created.status, 202, "a workspace create: {created:?}");
    let created_id = text(&created.body["workspaceId"]);
    rows.push(Audited {
        case: "a workspace create that was served",
        event_name: "CreateWorkspace",
        request_id: request_id("a workspace create that was served", &created),
        read_only: false,
        error_code: None,
        error_message: None,
        parameters: vec![("/alias", json!("audited-create"))],
        answered: vec![
            ("/workspaceId", json!(created_id)),
            ("/status/statusCode", json!(STATUS_CREATING)),
        ],
    });

    // A workspace the clock has made ACTIVE, which is what the definition rows below need.
    // The wait is a poll of the reader a client would poll, inside the shared harness.
    let workspace = amp.active_workspace(REGION, "audited").await;

    // A read of one resource: a reporting call, whose record carries no response document.
    let described = amp.describe(REGION, &workspace).await;
    assert_eq!(described.status, 200, "a workspace describe: {described:?}");
    rows.push(Audited {
        case: "a workspace describe that was served",
        event_name: "DescribeWorkspace",
        request_id: request_id("a workspace describe that was served", &described),
        read_only: true,
        error_code: None,
        error_message: None,
        parameters: vec![("/workspaceId", json!(workspace))],
        answered: Vec::new(),
    });

    // A create on a resource that has no ARN of its own: its record names the workspace the
    // change was addressed to, and reports the status the call answered.
    let definition = create_definition(&amp, REGION, &workspace, &block_scalar(), None).await;
    assert_eq!(
        definition.status, 202,
        "an alert manager definition create: {definition:?}"
    );
    rows.push(Audited {
        case: "an alert manager definition create that was served",
        event_name: "CreateAlertManagerDefinition",
        request_id: request_id(
            "an alert manager definition create that was served",
            &definition,
        ),
        read_only: false,
        error_code: None,
        error_message: None,
        parameters: vec![
            ("/workspaceId", json!(workspace)),
            (
                "/data",
                json!(aws_smithy_types::base64::encode(block_scalar())),
            ),
        ],
        answered: vec![("/status/statusCode", json!(DEFINITION_STATUS_CREATING))],
    });

    // The same create again, which the handler refuses: a call the account's API answered,
    // so event history holds it — under the code and the sentence the caller was answered
    // with, and with no response document.
    let refused = create_definition(&amp, REGION, &workspace, &block_scalar(), None).await;
    assert_eq!(
        refused.status, 409,
        "a second alert manager definition create: {refused:?}"
    );
    rows.push(Audited {
        case: "a second alert manager definition create that was refused",
        event_name: "CreateAlertManagerDefinition",
        request_id: request_id(
            "a second alert manager definition create that was refused",
            &refused,
        ),
        read_only: false,
        error_code: Some("ConflictException"),
        error_message: Some(text(&refused.body["message"])),
        parameters: vec![("/workspaceId", json!(workspace))],
        answered: Vec::new(),
    });

    // The one operation served off its own input binding, with a filter the framework's own
    // HTTP binding cannot read: it reaches its handler through the same audited path, so the
    // record reports the parameters that binding produced.
    let listed = amp.call("GET", "/scrapers?alias=audited", REGION, "").await;
    assert_eq!(listed.status, 200, "a scraper listing: {listed:?}");
    rows.push(Audited {
        case: "a scraper listing served off its own input binding",
        event_name: "ListScrapers",
        request_id: request_id("a scraper listing served off its own input binding", &listed),
        read_only: true,
        error_code: None,
        error_message: None,
        parameters: vec![("/filters/alias", json!(["audited"]))],
        answered: Vec::new(),
    });

    // A mutating call whose output declares no member: nothing was answered to report, so
    // the record carries no `responseElements` rather than an empty document.
    let renamed = amp
        .rename(REGION, &workspace, &json!({ "alias": "audited-renamed" }))
        .await;
    assert_eq!(renamed.status, 204, "a workspace rename: {renamed:?}");
    rows.push(Audited {
        case: "a workspace rename that answers no document",
        event_name: "UpdateWorkspaceAlias",
        request_id: request_id("a workspace rename that answers no document", &renamed),
        read_only: false,
        error_code: None,
        error_message: None,
        parameters: vec![
            ("/workspaceId", json!(workspace)),
            ("/alias", json!("audited-renamed")),
        ],
        answered: Vec::new(),
    });

    // A REPORTING call the handler refused: the record carries the operation's own
    // `readOnly` whatever the outcome was, beside the refusal the caller read.
    let missing = amp.describe(REGION, ABSENT_WORKSPACE).await;
    assert_eq!(
        missing.status, 404,
        "a describe of an absent workspace: {missing:?}"
    );
    rows.push(Audited {
        case: "a describe of an absent workspace that was refused",
        event_name: "DescribeWorkspace",
        request_id: request_id("a describe of an absent workspace that was refused", &missing),
        read_only: true,
        error_code: Some("ResourceNotFoundException"),
        error_message: Some(text(&missing.body["message"])),
        parameters: vec![("/workspaceId", json!(ABSENT_WORKSPACE))],
        answered: Vec::new(),
    });

    let records = recorded(&amp);
    assert!(
        !records.is_empty(),
        "the calls above must leave records in the account's event history; found none"
    );
    for row in &rows {
        let case = row.case;
        let record = joined_by_request_id(case, &records, &row.request_id);
        let call = &record.call;
        assert_eq!(
            (
                call.event_name.as_str(),
                call.event_source.as_str(),
                call.aws_region.as_str(),
                record.event_category.as_str(),
            ),
            (row.event_name, EVENT_SOURCE, REGION, EVENT_CATEGORY),
            "case {case:?}: expected the call to be recorded as {:?} of {EVENT_SOURCE} in \
             {REGION}, got {call:?}",
            row.event_name
        );
        assert_eq!(
            call.read_only, row.read_only,
            "case {case:?}: expected readOnly {}, got {}",
            row.read_only, call.read_only
        );
        assert_eq!(
            call.access_key_id.as_deref(),
            Some(PRESENTED_AKID),
            "case {case:?}: expected the record to name the key the request presented, got {:?}",
            call.access_key_id
        );
        assert_eq!(
            call.account_id,
            engine::emulator_account_id(),
            "case {case:?}: expected the account the call was served for, got {:?}",
            call.account_id
        );
        assert_eq!(
            call.error_code.as_deref(),
            row.error_code,
            "case {case:?}: expected errorCode {:?}, got {:?}",
            row.error_code,
            call.error_code
        );
        assert_eq!(
            call.error_message, row.error_message,
            "case {case:?}: expected errorMessage {:?}, got {:?}",
            row.error_message, call.error_message
        );
        for (pointer, expected) in &row.parameters {
            let found = call.request_parameters.pointer(pointer);
            assert_eq!(
                found,
                Some(expected),
                "case {case:?}: expected requestParameters{pointer} to be {expected}, got \
                 {found:?} in {}",
                call.request_parameters
            );
        }
        // The document CloudTrail reports for the event: what `LookupEvents` serves, and so
        // what a client reads the call, its parameters and its outcome out of.
        let document = record.to_cloudtrail_event_json();
        assert_eq!(
            (&document["eventName"], &document["eventSource"]),
            (&json!(row.event_name), &json!(EVENT_SOURCE)),
            "case {case:?}: the reported document must name the operation and this service's \
             event source, got {document}"
        );
        let answered = &document["responseElements"];
        if row.answered.is_empty() {
            assert!(
                answered.is_null(),
                "case {case:?}: a call that answered no data must be reported with no \
                 response elements, got {answered}"
            );
        } else {
            for (pointer, expected) in &row.answered {
                let found = answered.pointer(pointer);
                assert_eq!(
                    found,
                    Some(expected),
                    "case {case:?}: expected responseElements{pointer} to be {expected}, got \
                     {found:?} in {answered}"
                );
            }
        }
    }
}
