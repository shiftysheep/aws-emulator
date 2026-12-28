// SPDX-License-Identifier: CC0-1.0

//! `SearchQueues` over the queues one instance holds, and the sentence the queue plane states
//! for a queue it cannot resolve — both driven over HTTP through the same `MultiServiceRouter`
//! the emulator serves with.
//!
//! The rules under test:
//!
//! * A control-plane search reports the stored queues of the instance it is scoped to that its
//!   criteria and its search filter admit — a leaf condition comparing one documented field the
//!   way its comparison names, the queue-type leaf this criteria shape carries beside it,
//!   sub-conditions joined by AND or OR, and tag conditions read as an OR of ANDs — in ascending
//!   identifier order, with `ApproximateTotalCount` counting every match rather than the page.
//! * A page size outside the `@range` its member's target shape declares is refused by the
//!   operation with its own modelled `InvalidParameterException` (HTTP 400) naming the member
//!   and the bound the value broke — never the framework's `ValidationException`, which this
//!   operation does not model, and never the rejected value.
//! * A queue an operation of this plane addressed and the instance does not hold is
//!   `ResourceNotFoundException` (404) naming the resource kind and the `QueueId` the request
//!   carried, while the container instance keeps this service's fixed sentence.
//!
//! Each rule is asserted over a TABLE of inputs rather than one recorded call: the three
//! comparisons the model's enum declares over the three fields its own note documents (`name`,
//! `description`, `resourceID`), AND and OR nodes over them, the queue-type leaf, a field no
//! queue publishes; the tag filter in each of its three forms; both ends of the page-size bound
//! and the values either side of them; and every operation of the plane that resolves a
//! `QueueId`.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    INVALID_NEXT_TOKEN_MESSAGE, MAX_RESULT_500_MAXIMUM, MAX_RESULT_500_MINIMUM,
};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The name of the queue every new instance is born with, which stands beside the queues each
/// table creates (`crate::state::DEFAULT_QUEUE_NAMES`, as `CreateInstance` provisions them).
const BORN_QUEUE: &str = "BasicQueue";

/// The `QueueType` the create of a queue produces and the one value the queue-search criteria's
/// type leaf admits (`smithy_query(query="shape",shape="SearchableQueueType")` -> STANDARD).
const SEARCHABLE_QUEUE_TYPE: &str = "STANDARD";

/// `SearchQueues`: `POST /search-queues`, with the whole request in the body.
async fn search(connect: &Connect, body: Value) -> Answer {
    connect.send_answer("POST", "/search-queues", Some(body)).await
}

/// `CreateQueue`: `PUT /queues/{InstanceId}`.
async fn create(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer("PUT", &format!("/queues/{instance_id}"), Some(body))
        .await
}

/// `DescribeQueue`: `GET /queues/{InstanceId}/{QueueId}`.
async fn describe(connect: &Connect, instance_id: &str, queue_id: &str) -> Answer {
    connect
        .send_answer("GET", &format!("/queues/{instance_id}/{queue_id}"), None)
        .await
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["Message"]
        .as_str()
        .or_else(|| answer.body["message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// The sentence the queue plane states for a `QueueId` the instance does not hold, written out
/// here rather than read off the implementation so the suite pins the text itself.
fn queue_not_found(queue_id: &str) -> String {
    format!("Queue not found: {queue_id}")
}

/// The identifier of the hours of operation the instance was born with, read off
/// `ListHoursOfOperations` rather than minted here — what an update that must reach the QUEUE
/// lookup references, so it is not refused on the resource it references first.
async fn born_hours_id(connect: &Connect, instance_id: &str) -> String {
    let listed = connect
        .send_answer(
            "GET",
            &format!("/hours-of-operations-summary/{instance_id}"),
            None,
        )
        .await;
    listed.body["HoursOfOperationSummaryList"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("an instance holds its default hours, got {}", listed.body))
        .to_string()
}

/// The identifier of a quick connect created in this instance — a record an association can
/// name, so a row testing the QUEUE lookup is not refused on the quick connect first.
async fn created_quick_connect_id(connect: &Connect, instance_id: &str) -> String {
    let created = connect
        .send_answer(
            "PUT",
            &format!("/quick-connects/{instance_id}"),
            Some(json!({
                "Name": "Transfer out",
                "QuickConnectConfig": {
                    "QuickConnectType": "PHONE_NUMBER",
                    "PhoneConfig": { "PhoneNumber": "+12065550101" },
                },
            })),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "CreateQuickConnect: got {} {}",
        created.status,
        message_of(&created)
    );
    created.body["QuickConnectId"]
        .as_str()
        .unwrap_or_else(|| panic!("a QuickConnectId, got {}", created.body))
        .to_string()
}

/// A `CreateQueue` body. `Tags` travels only where it carries an entry: the modelled `TagMap`
/// admits no empty map (`smithy_query(query="shape",shape="TagMap")` -> length min 1).
fn queue_body(name: &str, description: Option<&str>, tags: Value) -> Value {
    let mut body = json!({ "Name": name, "HoursOfOperationId": ABSENT_ID });
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    if tags.as_object().is_some_and(|tags| !tags.is_empty()) {
        body["Tags"] = tags;
    }
    body
}

/// The fixture every table below searches: one instance holding the queue it was born with plus
/// four created ones, each differing in the fields a condition names and in the tags a filter
/// names, with the created identifiers by name.
async fn instance_with_queues(alias: &str) -> (Connect, String, Vec<(String, String)>) {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let fixtures: [(&str, Option<&str>, Value); 4] = [
        (
            "Transfer to Sales",
            Some("the sales desk"),
            json!({ "team": "sales", "tier": "gold" }),
        ),
        (
            "Transfer to Support",
            Some("the support desk"),
            json!({ "team": "support" }),
        ),
        ("Escalate to Sales", None, json!({})),
        ("Night line", Some("after hours"), json!({ "tier": "gold" })),
    ];
    let mut created = Vec::new();
    for (name, description, tags) in fixtures {
        let answer = create(
            &connect,
            &instance_id,
            queue_body(name, description, tags),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "CreateQueue {name:?}: got {} {}",
            answer.status,
            message_of(&answer)
        );
        let id = answer.body["QueueId"]
            .as_str()
            .unwrap_or_else(|| panic!("a QueueId for {name:?}, got {}", answer.body))
            .to_string();
        created.push((name.to_string(), id));
    }
    (connect, instance_id, created)
}

/// The names a search answered with, in the order it reported them.
fn names_of(answer: &Answer) -> Vec<String> {
    answer.body["Queues"]
        .as_array()
        .unwrap_or_else(|| panic!("a Queues list, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("a Name on every entry, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A search that has to be served, with the matched names sorted so a row states a SET.
async fn matched_names(connect: &Connect, case: &str, body: Value) -> (Vec<String>, i64) {
    let answer = search(connect, body).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    let mut names = names_of(&answer);
    names.sort();
    let count = answer.body["ApproximateTotalCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: an ApproximateTotalCount, got {}", answer.body));
    (names, count)
}

/// The names a row expects, as the sorted set `matched_names` hands back.
fn want(names: &[&str]) -> Vec<String> {
    let mut want: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    want.sort();
    want
}

/// A leaf criteria node on `field`, comparing `value` the way `comparison` names.
fn on(field: &str, value: &str, comparison: &str) -> Value {
    json!({
        "StringCondition": {
            "FieldName": field,
            "Value": value,
            "ComparisonType": comparison,
        }
    })
}

/// RULE: the criteria admit the stored queues whose named field relates to the value the way the
/// comparison names, with AND and OR nodes joining those conditions and the type leaf narrowing
/// by the queue's own type, and the answer counts every match.
#[tokio::test]
async fn the_criteria_admit_the_queues_their_conditions_name() {
    let (connect, instance_id, created) = instance_with_queues("queuesearch").await;
    let sales_id = created
        .iter()
        .find(|(name, _)| name == "Transfer to Sales")
        .map(|(_, id)| id.clone())
        .expect("the fixture created the sales queue");
    let every_queue = want(&[
        BORN_QUEUE,
        "Transfer to Sales",
        "Transfer to Support",
        "Escalate to Sales",
        "Night line",
    ]);
    let cases: [(&str, Value, Vec<String>); 12] = [
        ("no criteria at all", Value::Null, every_queue.clone()),
        (
            "an exact name",
            on("name", "Transfer to Sales", "EXACT"),
            want(&["Transfer to Sales"]),
        ),
        (
            "an exact name that is only a prefix",
            on("name", "Transfer", "EXACT"),
            want(&[]),
        ),
        (
            "a name prefix",
            on("name", "Transfer", "STARTS_WITH"),
            want(&["Transfer to Sales", "Transfer to Support"]),
        ),
        (
            "a name fragment",
            on("name", "to Sales", "CONTAINS"),
            want(&["Transfer to Sales", "Escalate to Sales"]),
        ),
        (
            "a description fragment",
            on("description", "desk", "CONTAINS"),
            want(&["Transfer to Sales", "Transfer to Support"]),
        ),
        (
            "the resource identifier",
            on("resourceID", &sales_id, "EXACT"),
            want(&["Transfer to Sales"]),
        ),
        (
            "an AND of a name and a description",
            json!({
                "AndConditions": [
                    on("name", "Sales", "CONTAINS"),
                    on("description", "desk", "CONTAINS"),
                ]
            }),
            want(&["Transfer to Sales"]),
        ),
        (
            "an OR of two names",
            json!({
                "OrConditions": [
                    on("name", "Night line", "EXACT"),
                    on("name", "Escalate", "STARTS_WITH"),
                ]
            }),
            want(&["Night line", "Escalate to Sales"]),
        ),
        (
            "the type every queue of this instance is of",
            json!({ "QueueTypeCondition": SEARCHABLE_QUEUE_TYPE }),
            every_queue.clone(),
        ),
        (
            "the type beside a name fragment",
            json!({
                "QueueTypeCondition": SEARCHABLE_QUEUE_TYPE,
                "StringCondition": {
                    "FieldName": "name",
                    "Value": "Night",
                    "ComparisonType": "STARTS_WITH",
                },
            }),
            want(&["Night line"]),
        ),
        (
            "a field no queue publishes",
            on("arn", "queue", "CONTAINS"),
            want(&[]),
        ),
    ];
    for (case, criteria, expected) in cases {
        let mut body = json!({ "InstanceId": instance_id });
        if !criteria.is_null() {
            body["SearchCriteria"] = criteria;
        }
        let (actual, count) = matched_names(&connect, case, body).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        let expected_count = i64::try_from(expected.len()).expect("a small count");
        assert_eq!(
            count, expected_count,
            "case {case:?}: expected ApproximateTotalCount {expected_count}, got {count}"
        );
    }
}

/// RULE: the search filter's tag conditions admit the queues whose tags satisfy them, its
/// OR-of-AND input being satisfied by any one inner list, and they narrow the same answer the
/// criteria do.
#[tokio::test]
async fn the_search_filter_narrows_by_the_tags_a_queue_carries() {
    let (connect, instance_id, _) = instance_with_queues("queuetags").await;
    let condition = |key: &str, value: &str| json!({ "TagKey": key, "TagValue": value });
    let cases: [(&str, Value, Value, Vec<String>); 6] = [
        (
            "one tag condition",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("team", "sales") } }),
            want(&["Transfer to Sales"]),
        ),
        (
            "a tag two of them carry",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("tier", "gold") } }),
            want(&["Transfer to Sales", "Night line"]),
        ),
        (
            "an AND of two tags",
            Value::Null,
            json!({
                "TagFilter": {
                    "AndConditions": [condition("team", "sales"), condition("tier", "gold")]
                }
            }),
            want(&["Transfer to Sales"]),
        ),
        (
            "an OR of two AND lists",
            Value::Null,
            json!({
                "TagFilter": {
                    "OrConditions": [
                        [condition("team", "support")],
                        [condition("tier", "gold")],
                    ]
                }
            }),
            want(&["Transfer to Support", "Transfer to Sales", "Night line"]),
        ),
        (
            "a tag nothing carries",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("team", "marketing") } }),
            want(&[]),
        ),
        (
            "a tag beside a name fragment",
            on("name", "Transfer", "STARTS_WITH"),
            json!({ "TagFilter": { "TagCondition": condition("tier", "gold") } }),
            want(&["Transfer to Sales"]),
        ),
    ];
    for (case, criteria, filter, expected) in cases {
        let mut body = json!({ "InstanceId": instance_id, "SearchFilter": filter });
        if !criteria.is_null() {
            body["SearchCriteria"] = criteria;
        }
        let (actual, count) = matched_names(&connect, case, body).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        let expected_count = i64::try_from(expected.len()).expect("a small count");
        assert_eq!(
            count, expected_count,
            "case {case:?}: expected ApproximateTotalCount {expected_count}, got {count}"
        );
    }
}

/// RULE: the page a search answers with carries at most the results the request asked for and a
/// token for what remains, every page counting all the matches; the last page carries no token,
/// and a token this service never issued is refused rather than read as the start of the scan.
#[tokio::test]
async fn the_search_pages_over_its_matches() {
    let (connect, instance_id, created) = instance_with_queues("queuepages").await;
    let held: Vec<String> = {
        // The born queue is in the store beside the created ones, so the walk is over every
        // identifier the instance holds, in the ascending order a page cursor cuts on.
        let listed = connect
            .send_answer("GET", &format!("/queues-summary/{instance_id}"), None)
            .await;
        let mut ids: Vec<String> = listed.body["QueueSummaryList"]
            .as_array()
            .unwrap_or_else(|| panic!("a QueueSummaryList, got {}", listed.body))
            .iter()
            .map(|summary| {
                summary["Id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("an Id on every summary, got {summary}"))
                    .to_string()
            })
            .collect();
        assert_eq!(
            ids.len(),
            created.len() + 1,
            "the fixture holds the created queues and the one the instance was born with, got \
             {ids:?}"
        );
        ids.sort();
        ids
    };

    for page_size in [1_i64, 2, 5, 500] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({ "InstanceId": instance_id, "MaxResults": page_size });
            if let Some(cursor) = token.as_deref() {
                body["NextToken"] = json!(cursor);
            }
            let answer = search(&connect, body).await;
            assert_eq!(
                answer.status,
                200,
                "case page size {page_size}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            let page = answer.body["Queues"]
                .as_array()
                .unwrap_or_else(|| panic!("a Queues list, got {}", answer.body))
                .len();
            assert!(
                i64::try_from(page).expect("a small page") <= page_size,
                "case page size {page_size}: a page carries at most {page_size} results, got \
                 {page}"
            );
            assert_eq!(
                answer.body["ApproximateTotalCount"].as_i64(),
                Some(i64::try_from(held.len()).expect("a small count")),
                "case page size {page_size}: every page counts all the matches, got {}",
                answer.body
            );
            walked.extend(
                answer.body["Queues"]
                    .as_array()
                    .expect("a Queues list")
                    .iter()
                    .map(|entry| {
                        entry["QueueId"]
                            .as_str()
                            .unwrap_or_else(|| panic!("a QueueId, got {entry}"))
                            .to_string()
                    }),
            );
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case page size {page_size}: the walk must end, got {pages} pages"
            );
            match answer.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, held,
            "case page size {page_size}: expected every queue once in identifier order, got \
             {walked:?}"
        );
    }

    // A cursor this service never issued names no position in the scan, in the one sentence
    // every paginated operation of this service states for one.
    let refused = search(
        &connect,
        json!({ "InstanceId": instance_id, "NextToken": "not-a-cursor" }),
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "an unissued cursor is refused, got {} {}",
        refused.status,
        message_of(&refused)
    );
    assert_eq!(
        refused.error_code, "InvalidParameterException",
        "an unissued cursor is the modelled InvalidParameterException, got {}",
        refused.error_code
    );
    let actual = message_of(&refused);
    assert_eq!(
        actual, INVALID_NEXT_TOKEN_MESSAGE,
        "an unissued cursor states this service's one sentence for a page token, got {actual:?}"
    );
}

/// RULE: a page size outside the `@range` its member's target shape declares is refused with the
/// operation's own modelled `InvalidParameterException` naming the member and the bound the value
/// broke — never the framework's `ValidationException`, and never quoting the rejected value.
///
/// The rows walk both published bounds (`MaxResult500`, range min 1 max 500) and the values
/// either side of each, so neither end is read off one recorded call.
#[tokio::test]
async fn a_page_size_outside_its_modelled_range_is_refused_by_this_operation() {
    let (connect, instance_id, _) = instance_with_queues("queuepagesize").await;
    let above = format!("The value for MaxResults must be less than or equal to {MAX_RESULT_500_MAXIMUM}");
    let below =
        format!("The value for MaxResults must be greater than or equal to {MAX_RESULT_500_MINIMUM}");

    // (case, MaxResults, the sentence it is refused with — None where the value is admitted)
    let cases: [(&str, i64, Option<&str>); 7] = [
        ("the range minimum", i64::from(MAX_RESULT_500_MINIMUM), None),
        ("inside the range", 2, None),
        ("the range maximum", i64::from(MAX_RESULT_500_MAXIMUM), None),
        (
            "one past the range maximum",
            i64::from(MAX_RESULT_500_MAXIMUM) + 1,
            Some(above.as_str()),
        ),
        ("far past the range maximum", 5_000, Some(above.as_str())),
        (
            "one below the range minimum",
            i64::from(MAX_RESULT_500_MINIMUM) - 1,
            Some(below.as_str()),
        ),
        ("a negative page size", -1, Some(below.as_str())),
    ];
    for (case, max_results, refusal) in cases {
        let answer = search(
            &connect,
            json!({ "InstanceId": instance_id, "MaxResults": max_results }),
        )
        .await;
        let actual = message_of(&answer);
        match refusal {
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected the page size to be admitted, got {} {actual}",
                    answer.status
                );
            }
            Some(expected) => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} {actual}",
                    answer.status
                );
                assert_eq!(
                    answer.error_code, "InvalidParameterException",
                    "case {case:?}: expected the modelled InvalidParameterException, got {:?}",
                    answer.error_code
                );
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected message {expected:?}, got {actual:?}"
                );
                assert!(
                    !actual.contains(&max_results.to_string()),
                    "case {case:?}: the refusal quotes no rejected value, got {actual:?}"
                );
            }
        }
    }
}

/// RULE: the search projects a queue as the search reports one — both outbound configurations
/// present whatever the queue carries, and no modification stamp at all — while the READ of the
/// same queue reports the stamp and omits a configuration the queue does not carry.
///
/// The rows cross a queue configured with an outbound caller configuration and one configured
/// with neither, so the projection is asserted on what the create stored as well as on what it
/// did not.
#[tokio::test]
async fn a_searched_queue_is_projected_as_a_search_reports_one() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("queueprojection"))
        .await;
    let caller_id_name = "Support line";
    let configured = create(
        &connect,
        &instance_id,
        json!({
            "Name": "Configured",
            "HoursOfOperationId": ABSENT_ID,
            "OutboundCallerConfig": { "OutboundCallerIdName": caller_id_name },
        }),
    )
    .await;
    assert_eq!(
        configured.status,
        200,
        "CreateQueue with an outbound caller configuration: got {} {}",
        configured.status,
        message_of(&configured)
    );

    for (case, name, expected_caller_id_name) in [
        ("the queue the instance was born with", BORN_QUEUE, None),
        (
            "a queue created with an outbound caller configuration",
            "Configured",
            Some(caller_id_name),
        ),
    ] {
        let answer = search(
            &connect,
            json!({
                "InstanceId": instance_id,
                "SearchCriteria": on("name", name, "EXACT"),
            }),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status,
            message_of(&answer)
        );
        let entry = answer.body["Queues"][0].clone();
        assert_eq!(
            entry["Name"],
            json!(name),
            "case {case:?}: expected the queue {name:?}, got {entry}"
        );
        // Both outbound configurations are reported whatever the queue carries.
        assert!(
            entry["OutboundCallerConfig"].is_object() && entry["OutboundEmailConfig"].is_object(),
            "case {case:?}: a searched queue reports both outbound configurations, got {entry}"
        );
        assert_eq!(
            entry["OutboundCallerConfig"]["OutboundCallerIdName"].as_str(),
            expected_caller_id_name,
            "case {case:?}: expected the stored caller id name {expected_caller_id_name:?}, got \
             {entry}"
        );
        // The search carries no modification stamp.
        for member in ["LastModifiedTime", "LastModifiedRegion"] {
            assert!(
                entry.get(member).is_none(),
                "case {case:?}: a searched queue carries no {member}, got {entry}"
            );
        }

        // The READ of the same queue is the other projection: it reports the stamp, and omits
        // an outbound configuration the queue does not carry.
        let queue_id = entry["QueueId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a QueueId, got {entry}"))
            .to_string();
        let read = describe(&connect, &instance_id, &queue_id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: DescribeQueue got {} {}",
            read.status,
            message_of(&read)
        );
        let queue = read.body["Queue"].clone();
        assert!(
            queue["LastModifiedTime"].is_number() && queue["LastModifiedRegion"].is_string(),
            "case {case:?}: a read reports the modification stamp, got {queue}"
        );
        assert!(
            queue.get("OutboundEmailConfig").is_none(),
            "case {case:?}: a read omits an outbound configuration the queue does not carry, got \
             {queue}"
        );
    }
}

/// RULE: the instance a search is scoped to is resolved before anything is reported — a label
/// the service could never have minted is the bad parameter it is, and one this account does not
/// hold is this service's fixed not-found sentence, never an empty page.
#[tokio::test]
async fn the_instance_a_search_names_is_resolved_first() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("queuescope")).await;
    let cases: [(&str, &str, u16, &str, &str); 5] = [
        ("an instance this account holds", &instance_id, 200, "", ""),
        (
            "an identifier of the minted form that names nothing",
            ABSENT_ID,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "a label of no form this service mints",
            "not-an-instance",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an instance ARN",
            "arn:aws:connect:us-east-1:000000000000:instance/11111111-2222-3333-4444-555555555555",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an identifier one group short of the minted form",
            "11111111-2222-3333-4444",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
    ];
    for (case, label, status, error_code, message) in cases {
        let answer = search(&connect, json!({ "InstanceId": label })).await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if status == 200 {
            // The instance holds only the queue it was born with, so the search reports that
            // one and counts it.
            assert_eq!(
                names_of(&answer),
                vec![BORN_QUEUE.to_string()],
                "case {case:?}: expected the queue the instance was born with, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the modelled {error_code}, got {}",
            answer.error_code
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }
}

/// RULE: the search reports the stored records, so a queue a delete dropped leaves it while the
/// others stay — and every operation of this plane that then addresses that identifier names the
/// queue it could not resolve, with the identifier the request carried.
#[tokio::test]
async fn a_deleted_queue_leaves_the_search_and_is_named_by_the_refusals() {
    let (connect, instance_id, created) = instance_with_queues("queuedeleted").await;
    let (dropped_name, dropped_id) = created
        .iter()
        .find(|(name, _)| name == "Transfer to Sales")
        .cloned()
        .expect("the fixture created the sales queue");

    let (before, count_before) = matched_names(
        &connect,
        "before the delete",
        json!({ "InstanceId": instance_id }),
    )
    .await;
    assert!(
        before.contains(&dropped_name) && count_before == 5,
        "before the delete: expected every queue of the fixture, got {before:?} counted \
         {count_before}"
    );

    let deleted = connect
        .send_answer(
            "DELETE",
            &format!("/queues/{instance_id}/{dropped_id}"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status,
        200,
        "DeleteQueue: got {} {}",
        deleted.status,
        message_of(&deleted)
    );

    let (after, count_after) = matched_names(
        &connect,
        "after the delete",
        json!({ "InstanceId": instance_id }),
    )
    .await;
    assert_eq!(
        after,
        want(&[
            BORN_QUEUE,
            "Transfer to Support",
            "Escalate to Sales",
            "Night line",
        ]),
        "after the delete: expected the queues that remain, got {after:?}"
    );
    assert_eq!(
        count_after, 4,
        "after the delete: expected ApproximateTotalCount 4, got {count_after}"
    );

    // Every operation of this plane that resolves a `QueueId` names the queue it could not
    // resolve, for the identifier a delete dropped and for one that was never created alike.
    // The hours of operation an update references is the one the instance was born with, so the
    // row reaches the queue lookup rather than being refused on the resource it references.
    let hours_id = born_hours_id(&connect, &instance_id).await;
    // The quick connect an association names is a record of this instance, resolved before the
    // queue, so the row names one that does resolve and reaches the queue lookup.
    let quick_connect_id = created_quick_connect_id(&connect, &instance_id).await;
    // (case, method, URI, body)
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "DescribeQueue",
            "GET",
            format!("/queues/{instance_id}/{{id}}"),
            None,
        ),
        (
            "DeleteQueue",
            "DELETE",
            format!("/queues/{instance_id}/{{id}}"),
            None,
        ),
        (
            "UpdateQueueMaxContacts",
            "POST",
            format!("/queues/{instance_id}/{{id}}/max-contacts"),
            Some(json!({ "MaxContacts": 7 })),
        ),
        (
            "UpdateQueueHoursOfOperation",
            "POST",
            format!("/queues/{instance_id}/{{id}}/hours-of-operation"),
            Some(json!({ "HoursOfOperationId": hours_id })),
        ),
        (
            "ListQueueQuickConnects",
            "GET",
            format!("/queues/{instance_id}/{{id}}/quick-connects"),
            None,
        ),
        (
            "AssociateQueueQuickConnects",
            "POST",
            format!("/queues/{instance_id}/{{id}}/associate-quick-connects"),
            Some(json!({ "QuickConnectIds": [quick_connect_id] })),
        ),
    ];
    for (queue_case, queue_id) in [
        ("the identifier a delete dropped", dropped_id.as_str()),
        ("an identifier that was never created", ABSENT_ID),
    ] {
        for (operation, method, uri, body) in &rows {
            let answer = connect
                .send_answer(method, &uri.replace("{id}", queue_id), body.clone())
                .await;
            assert_eq!(
                answer.status,
                404,
                "case {queue_case:?}/{operation}: expected HTTP 404, got {} {}",
                answer.status,
                message_of(&answer)
            );
            assert_eq!(
                answer.error_code, "ResourceNotFoundException",
                "case {queue_case:?}/{operation}: expected ResourceNotFoundException, got {:?}",
                answer.error_code
            );
            let actual = message_of(&answer);
            let expected = queue_not_found(queue_id);
            assert_eq!(
                actual, expected,
                "case {queue_case:?}/{operation}: expected message {expected:?}, got {actual:?}"
            );
        }
    }

    // The CONTAINER instance keeps this service's fixed sentence: a queue that does resolve,
    // under an instance this account does not hold, quotes nothing the request carried.
    let (_, live_id) = created
        .iter()
        .find(|(name, _)| name == "Night line")
        .cloned()
        .expect("the fixture created the night queue");
    let answer = describe(&connect, ABSENT_ID, &live_id).await;
    assert_eq!(
        (answer.status, message_of(&answer).as_str()),
        (404, RESOURCE_NOT_FOUND),
        "an absent instance states the fixed sentence, got {} {}",
        answer.status,
        answer.body
    );
}
