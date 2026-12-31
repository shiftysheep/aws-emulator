// SPDX-License-Identifier: CC0-1.0

//! Two rules about what every call this front door serves LEAVES BEHIND, asserted over a
//! table of calls rather than one recorded request:
//!
//! 1. every response names the request it answered, in the one header AWS carries that id in
//!    (`crate::wire::REQUEST_ID_HEADER`) — a success, a modelled refusal and a request
//!    refused before any handler ran alike, each under an id of its own; and
//! 2. every call that reaches an operation is recorded as a management event of
//!    `eks.amazonaws.com` in the account's event history — the one log CloudTrail's
//!    `LookupEvents` reads — carrying the Region it was served in, the account it was served
//!    for, the operation's own read/write kind, the parameters it was dispatched with, the
//!    id the CALLER was answered under, and, for a refusal, the fault shape's name as
//!    `errorCode` with the document the refusal answered as `responseElements`.
//!
//! The rows differ along what those rules generalise over: the kind of call (a create, a
//! list, a delete), whether it was accepted or refused, and whether the operation reads or
//! changes. The recorded instance the rules were filed from — a refused `DeleteCluster` of a
//! name nothing holds, beside a `ListClusters` carrying a page size — is one row of each.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, delete, describe, list, minimal_request, REGION};
use crate::wire::{call, emulator_with_engine, Answer};

/// The `eventSource` CloudTrail stamps on every record of this service, as this service's
/// model states it (`awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "eks.amazonaws.com";

/// The account every record of this emulator is made for.
const ACCOUNT_ID: &str = "000000000000";

/// The fault shape a call addressed to a cluster nothing holds is refused with
/// (`ResourceNotFoundException`, `@httpError` 404), which is also its `errorCode`.
const CLUSTER_MISSING_CODE: &str = "ResourceNotFoundException";

/// Every record in the account's event history, oldest first, as the CloudTrail event
/// document a lookup reports for it.
fn recorded(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<ManagementEventLog>();
    let guard = log.lock();
    guard
        .iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The ONE record of a call to `event_name` answered under `request_id`, or a failure naming
/// the case: a record is joined to the response it belongs to by the id that response carried,
/// which is the whole point of the id being on both.
fn record_of(records: &[Value], case: &str, event_name: &str, request_id: &str) -> Value {
    let mut matched: Vec<&Value> = records
        .iter()
        .filter(|record| {
            record["eventName"] == Value::String(event_name.to_string())
                && record["requestID"] == Value::String(request_id.to_string())
        })
        .collect();
    assert_eq!(
        matched.len(),
        1,
        "case {case:?}: expected exactly one {event_name} record naming request \
         {request_id:?}, got {matched:?} of {records:?}"
    );
    matched.remove(0).clone()
}

/// The id a response names its request by, or a failure naming the case — every response of
/// this service carries one.
fn request_id(case: &str, answer: &Answer) -> String {
    answer
        .request_id
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the response named no request, got {answer:?}"))
}

/// A cluster this account holds, created through the API so the record of its creation is in
/// event history beside the rest.
async fn given_a_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    let created = create(router, &minimal_request(name)).await;
    assert_eq!(
        created.status, 200,
        "setup: expected HTTP 200 from CreateCluster {name:?}, got {created:?}"
    );
    created
}

// ---------------------------------------------------------------------------
// RULE: every response names the request it answered.
// ---------------------------------------------------------------------------

/// The table spans the layers that can answer a request: an operation's success, an
/// operation's modelled refusal, a refusal this service words before any handler runs, and a
/// request that names no operation of this service at all. Every one of them is a response a
/// client reads a request id off.
#[tokio::test]
async fn every_response_names_the_request_it_answered() {
    let (router, _engine) = emulator_with_engine();
    given_a_cluster(&router, "named-request").await;

    let cases: Vec<(&str, Answer)> = vec![
        (
            "an accepted read of one cluster",
            describe(&router, "named-request").await,
        ),
        (
            "an accepted list carrying a page size",
            list(&router, "maxResults=67").await,
        ),
        (
            "a modelled refusal an operation answered",
            describe(&router, "nothing-of-that-name").await,
        ),
        (
            "a refusal worded before any handler ran",
            create(&router, &serde_json::json!({ "name": "" })).await,
        ),
        (
            "a request naming no operation of this service",
            call(&router, REGION, "GET", "/no-such-collection", "").await,
        ),
    ];

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (case, answer) in &cases {
        let reported = request_id(case, answer);
        assert!(
            !reported.trim().is_empty(),
            "case {case:?}: expected a non-empty request id, got {reported:?}"
        );
        assert!(
            seen.insert(reported.clone()),
            "case {case:?}: two responses named the same request {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: every call that reaches an operation is recorded in event history.
// ---------------------------------------------------------------------------

/// What one row expects of the record its call left behind.
struct Expected {
    /// The operation's modelled name, which is the `eventName` CloudTrail publishes it under.
    event_name: &'static str,
    /// Whether the operation only REPORTS state — the event's `readOnly`.
    read_only: bool,
    /// The fault shape's name a refused call records as its `errorCode`; `None` for a call
    /// that was served.
    error_code: Option<&'static str>,
    /// The members the record must carry as `requestParameters`, each as `(member, value)`.
    request_parameters: Vec<(&'static str, Value)>,
    /// The whole document the record must carry as `responseElements`, for a row that states
    /// it; `None` where the row only asserts the members above.
    response_elements: Option<Value>,
}

/// The table spans the kinds of call this rule generalises over: a create and a delete that
/// CHANGE the account's clusters, a list and a read that only REPORT them, and the accepted
/// and refused form of each — the refused `DeleteCluster` of a name nothing holds being the
/// recorded instance the rule was filed from.
#[tokio::test]
async fn every_served_call_is_recorded_as_a_management_event() {
    let (router, engine) = emulator_with_engine();
    let absent = "never-created-cluster";

    let created = given_a_cluster(&router, "recorded-cluster").await;
    let listed = list(&router, "maxResults=59").await;
    let read_absent = describe(&router, absent).await;
    let delete_absent = delete(&router, absent).await;
    let deleted = delete(&router, "recorded-cluster").await;

    let cases: Vec<(&str, &Answer, Expected)> = vec![
        (
            "an accepted create",
            &created,
            Expected {
                event_name: "CreateCluster",
                read_only: false,
                error_code: None,
                request_parameters: vec![("name", Value::String("recorded-cluster".to_string()))],
                response_elements: None,
            },
        ),
        (
            "an accepted list carrying a page size",
            &listed,
            Expected {
                event_name: "ListClusters",
                read_only: true,
                error_code: None,
                request_parameters: vec![("maxResults", Value::from(59))],
                // A read answers the state it reported, which CloudTrail does not carry as
                // response elements.
                response_elements: Some(Value::Null),
            },
        ),
        (
            "a refused read of a cluster nothing holds",
            &read_absent,
            Expected {
                event_name: "DescribeCluster",
                read_only: true,
                error_code: Some(CLUSTER_MISSING_CODE),
                request_parameters: vec![("name", Value::String(absent.to_string()))],
                response_elements: Some(serde_json::json!({
                    "clusterName": absent,
                    "message": format!("No cluster found for name: {absent}."),
                })),
            },
        ),
        (
            "a refused delete of a cluster nothing holds",
            &delete_absent,
            Expected {
                event_name: "DeleteCluster",
                read_only: false,
                error_code: Some(CLUSTER_MISSING_CODE),
                request_parameters: vec![("name", Value::String(absent.to_string()))],
                response_elements: Some(serde_json::json!({
                    "clusterName": absent,
                    "message": format!("No cluster found for name: {absent}."),
                })),
            },
        ),
        (
            "an accepted delete",
            &deleted,
            Expected {
                event_name: "DeleteCluster",
                read_only: false,
                error_code: None,
                request_parameters: vec![("name", Value::String("recorded-cluster".to_string()))],
                response_elements: None,
            },
        ),
    ];

    let records = recorded(&engine);
    for (case, answer, expected) in &cases {
        let reported = request_id(case, answer);
        let record = record_of(&records, case, expected.event_name, &reported);

        for (member, value) in [
            ("eventSource", Value::String(EVENT_SOURCE.to_string())),
            ("awsRegion", Value::String(REGION.to_string())),
            (
                "recipientAccountId",
                Value::String(ACCOUNT_ID.to_string()),
            ),
            ("eventType", Value::String("AwsApiCall".to_string())),
            ("readOnly", Value::Bool(expected.read_only)),
        ] {
            assert_eq!(
                record[member], value,
                "case {case:?}: expected {member} {value}, got {}",
                record[member]
            );
        }

        assert_eq!(
            record.get("errorCode").and_then(Value::as_str),
            expected.error_code,
            "case {case:?}: expected errorCode {:?}, got {record}",
            expected.error_code
        );
        // The refusal's text is stated in the document the call answered, so the record does
        // not state it a second time.
        assert!(
            record.get("errorMessage").is_none(),
            "case {case:?}: a record of this API states the refusal in the document the call \
             answered and carries no errorMessage, got {record}"
        );

        for (member, value) in &expected.request_parameters {
            assert_eq!(
                record["requestParameters"][member], *value,
                "case {case:?}: expected requestParameters.{member} {value}, got {}",
                record["requestParameters"]
            );
        }

        if let Some(answered) = &expected.response_elements {
            // Read through `get`, not through indexing: indexing yields null for an ABSENT
            // member too, so a row expecting null would pass against a record that carries
            // no such member at all.
            assert_eq!(
                record.get("responseElements"),
                Some(answered),
                "case {case:?}: expected responseElements {answered}, got {record}"
            );
        }
    }

    // An accepted mutation records what it answered, which is how a reader of event history
    // learns the identifiers the call handed out.
    let create_record = record_of(
        &records,
        "an accepted create",
        "CreateCluster",
        &request_id("an accepted create", &created),
    );
    assert_eq!(
        create_record["responseElements"]["cluster"]["name"],
        Value::String("recorded-cluster".to_string()),
        "an accepted create records the cluster it answered, got {}",
        create_record["responseElements"]
    );
}

/// RULE: the log is APPEND-ONLY — a later call adds its own record and changes none of the
/// records already there, so a reader of event history sees one stable history rather than a
/// rewritten one. Held over the call that is easiest to get wrong: a READ, which CloudTrail
/// records exactly as it records a change, with `readOnly` true.
#[tokio::test]
async fn a_later_call_appends_its_record_and_rewrites_none() {
    let (router, engine) = emulator_with_engine();
    given_a_cluster(&router, "stable-history").await;

    let before = recorded(&engine);
    let read = describe(&router, "stable-history").await;
    assert_eq!(
        read.status, 200,
        "setup: expected HTTP 200 from DescribeCluster, got {read:?}"
    );
    let after = recorded(&engine);

    assert_eq!(
        after.len(),
        before.len() + 1,
        "a read appends exactly one record: {before:?} then {after:?}"
    );
    assert_eq!(
        after[..before.len()],
        before[..],
        "the records already in event history must not change: {before:?} then {after:?}"
    );
    let appended = after
        .last()
        .expect("the record the read appended")
        .clone();
    for (member, value) in [
        ("eventName", Value::String("DescribeCluster".to_string())),
        ("eventSource", Value::String(EVENT_SOURCE.to_string())),
        ("readOnly", Value::Bool(true)),
        (
            "requestID",
            Value::String(request_id("an accepted read", &read)),
        ),
    ] {
        assert_eq!(
            appended[member], value,
            "expected the appended record's {member} to be {value}, got {appended}"
        );
    }
}
