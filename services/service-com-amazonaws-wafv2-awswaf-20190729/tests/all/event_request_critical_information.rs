// SPDX-License-Identifier: CC0-1.0

//! What the API-security event APIs answer a request that leaves out information the
//! call cannot be made without, and one that asks two questions about one filter field,
//! end to end over the wire.
//!
//! The rules this suite pins, each over a TABLE spanning its class rather than over the
//! one request that exposed it:
//!
//! 1. A request that reaches WAF without a member the call cannot be made WITHOUT is
//!    refused with `AccessDeniedException` — a code neither operation models — and the
//!    omission is reported against the REQUEST: the fixed lead text `Critical information
//!    is missing in your request: `, then the request shape rendered
//!    `<Shape>(<member>=<value>, …).` with every member the model declares, in the
//!    model's order, carrying the value the request sent and `null` for the ones it left
//!    out. It is the same refusal the web ACL identifier operations answer
//!    ([`crate::web_acl_identifier_refusals`]); `GetEvent` and `ListEventsByWebACL` are
//!    the event APIs that join it, `GetEvent$Scope`/`$EventId`/`$WebAclArn` and
//!    `ListEventsByWebACL$Scope`/`$WebAclArn` being the `@required` members
//!    (`smithy_query(query="operation",operation="GetEvent")`).
//! 2. A `Filters` list is a set of conditions, one per field, that an event has to
//!    satisfy, so a request naming one filter key TWICE asks two questions about one
//!    field and is refused with `WAFInvalidParameterException` and the duplicated key as
//!    the sentence's only variable part — spelled the way WAF spells a filter key in
//!    prose. A list whose keys are distinct narrows rather than refusing.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::EVENT_FILTER_KEY_VALUES;

use crate::web_acl_lifecycle::{visibility, Waf};

/// The namespace these calls are made in. A scope is only the namespace a call is made
/// in and these judgements are about the request's own members, so one namespace carries
/// the tables.
const REGIONAL: &str = "REGIONAL";

/// The error code WAF answers a request that leaves out information it cannot act
/// without. Neither event operation models it
/// (`smithy_query(query="operation",operation="GetEvent")` lists four errors, and this is
/// not among them), which is the point: it is WAF's own refusal and not the request
/// validator's.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The error code a filter list WAF will not read carries: the one parameter failure both
/// listings bind.
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// An `EntityId`-shaped id (`^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$`), the form
/// `GetEvent$EventId` takes.
const EVENT_ID: &str = "11111111-2222-4333-8444-555555555555";

/// The error body's message member, whichever casing the shape models.
fn error_message(body: &Value) -> &str {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Create a web ACL in `scope` and answer its ARN.
async fn create_web_acl(waf: &Waf, scope: &str, name: &str) -> String {
    waf.ok(
        "CreateWebACL",
        json!({
            "Name": name,
            "Scope": scope,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "Rules": [],
        }),
    )
    .await["Summary"]["ARN"]
        .as_str()
        .expect("Summary.ARN")
        .to_string()
}

/// Rule 1 for `GetEvent`: each of its three `@required` members, left out on its own and
/// together with the others, earns the omission refusal naming every member.
///
/// The rows differ along WHICH member is absent and how many are — the one the recorded
/// request left out, each of the other two, two at a time, and all three — so the rule
/// turns on the omission and not on one member.
#[tokio::test]
async fn get_event_refuses_a_request_that_omits_a_member_it_cannot_act_without() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "event-omission").await;

    let rows: Vec<(&str, Value, String)> = vec![
        (
            "no web ACL ARN",
            json!({ "Scope": REGIONAL, "EventId": EVENT_ID }),
            format!("GetEventRequest(scope={REGIONAL}, eventId={EVENT_ID}, webAclArn=null)"),
        ),
        (
            "no event id",
            json!({ "Scope": REGIONAL, "WebAclArn": &web_acl_arn }),
            format!("GetEventRequest(scope={REGIONAL}, eventId=null, webAclArn={web_acl_arn})"),
        ),
        (
            "no scope",
            json!({ "EventId": EVENT_ID, "WebAclArn": &web_acl_arn }),
            format!("GetEventRequest(scope=null, eventId={EVENT_ID}, webAclArn={web_acl_arn})"),
        ),
        (
            "only an event id",
            json!({ "EventId": EVENT_ID }),
            format!("GetEventRequest(scope=null, eventId={EVENT_ID}, webAclArn=null)"),
        ),
        (
            "only a web ACL ARN",
            json!({ "WebAclArn": &web_acl_arn }),
            format!("GetEventRequest(scope=null, eventId=null, webAclArn={web_acl_arn})"),
        ),
        (
            "no member at all",
            json!({}),
            "GetEventRequest(scope=null, eventId=null, webAclArn=null)".to_string(),
        ),
    ];

    for (case, request, rendering) in rows {
        let body = waf.refused("GetEvent", request, ACCESS_DENIED, case).await;
        assert_eq!(
            error_message(&body),
            format!("Critical information is missing in your request: {rendering}."),
            "case {case:?}: the refusal must render the request shape, got {body}"
        );
    }

    // The contrast row: the same call with every member present reaches the lookup, where
    // an id nothing minted is the missing-resource failure rather than this one.
    let body = waf
        .refused(
            "GetEvent",
            json!({ "Scope": REGIONAL, "EventId": EVENT_ID, "WebAclArn": &web_acl_arn }),
            "WAFNonexistentItemException",
            "every member present",
        )
        .await;
    assert!(
        !error_message(&body).starts_with("Critical information is missing"),
        "case \"every member present\": a complete request is resolved, not refused for an \
         omission, got {body}"
    );
}

/// Rule 1 for `ListEventsByWebACL`: the same refusal, rendering all ten members the model
/// declares — so the members the request DID carry are echoed beside the absent ones.
///
/// The rows differ along which required member is absent and along how much of the rest
/// of the request is filled in, including a row that carries a window, a filter list and
/// a page size, so each member's rendering is pinned rather than only the all-null one.
#[tokio::test]
async fn list_events_by_web_acl_refuses_a_request_that_omits_a_member_it_cannot_act_without() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "listing-omission").await;

    let rows: Vec<(&str, Value, String)> = vec![
        (
            "no web ACL ARN",
            json!({ "Scope": REGIONAL }),
            format!(
                "ListEventsByWebACLRequest(scope={REGIONAL}, webAclArn=null, timeWindow=null, \
                 filters=null, apiPatternFilters=null, limit=null, nextMarker=null, \
                 sortOrder=null, sortBy=null, include=null)"
            ),
        ),
        (
            "no scope",
            json!({ "WebAclArn": &web_acl_arn }),
            format!(
                "ListEventsByWebACLRequest(scope=null, webAclArn={web_acl_arn}, \
                 timeWindow=null, filters=null, apiPatternFilters=null, limit=null, \
                 nextMarker=null, sortOrder=null, sortBy=null, include=null)"
            ),
        ),
        (
            "no member at all",
            json!({}),
            "ListEventsByWebACLRequest(scope=null, webAclArn=null, timeWindow=null, \
             filters=null, apiPatternFilters=null, limit=null, nextMarker=null, \
             sortOrder=null, sortBy=null, include=null)"
                .to_string(),
        ),
        (
            "every other member filled in",
            json!({
                "Scope": REGIONAL,
                "TimeWindow": { "StartTime": 1_767_225_600_i64, "EndTime": 1_767_229_200_i64 },
                "Filters": [{ "Name": "EVENT_CATEGORY", "Values": ["API_SECURITY"] }],
                "ApiPatternFilters": [{ "Method": "GET", "PathPattern": "/api", "Port": 443 }],
                "Limit": 7,
                "NextMarker": "a-marker",
                "SortOrder": "ASC",
                "SortBy": "START_TIME",
                "Include": ["TIMELINE"],
            }),
            format!(
                "ListEventsByWebACLRequest(scope={REGIONAL}, webAclArn=null, \
                 timeWindow=TimeWindow(startTime=2026-01-01T00:00:00Z, \
                 endTime=2026-01-01T01:00:00Z), \
                 filters=[EventFilter(name=EVENT_CATEGORY, values=[API_SECURITY])], \
                 apiPatternFilters=[ApiPatternFilter(method=GET, pathPattern=/api, port=443, \
                 domains=null)], limit=7, nextMarker=a-marker, sortOrder=ASC, \
                 sortBy=START_TIME, include=[TIMELINE])"
            ),
        ),
    ];

    for (case, request, rendering) in rows {
        let body = waf
            .refused("ListEventsByWebACL", request, ACCESS_DENIED, case)
            .await;
        assert_eq!(
            error_message(&body),
            format!("Critical information is missing in your request: {rendering}."),
            "case {case:?}: the refusal must render the request shape, got {body}"
        );
    }

    // The contrast row: both required members present is a report, not a refusal.
    let page = waf
        .ok(
            "ListEventsByWebACL",
            json!({ "Scope": REGIONAL, "WebAclArn": &web_acl_arn }),
        )
        .await;
    assert_eq!(
        page["Events"],
        json!([]),
        "case \"both required members present\": expected the empty page a quiet web ACL \
         answers, got {page}"
    );
}

/// An `EventFilterKey` as WAF spells it in prose: the enum token's words joined in
/// PascalCase.
///
/// Written out here from the enum's own values
/// (`smithy_query(query="shape",shape="EventFilterKey")` → `EVENT_CATEGORY`,
/// `RESOURCE_ARN`) rather than imported, so this suite pins the spelling and not merely
/// its reuse.
fn spelled(key: &str) -> &'static str {
    match key {
        "EVENT_CATEGORY" => "EventCategory",
        "RESOURCE_ARN" => "ResourceArn",
        other => panic!("case {other:?}: the enum grew a value this table does not spell"),
    }
}

/// The values a filter of `key` narrows by, each one a value that key accepts.
fn values_for(key: &str, web_acl_arn: &str) -> Value {
    match key {
        "EVENT_CATEGORY" => json!(["API_SECURITY"]),
        _ => json!([web_acl_arn]),
    }
}

/// Rule 2: two filters sharing a `Name` are refused by both listings, and the sentence
/// names the duplicated key.
///
/// The table spans every value `EventFilterKey` declares, crossed with the two operations
/// that take a filter list, so the rule is about a repeated NAME and not about one key or
/// one operation. The contrast rows are the same lists with distinct names, which narrow.
#[tokio::test]
async fn a_filter_name_written_twice_is_refused_by_both_event_listings() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "duplicate-filters").await;

    for key in EVENT_FILTER_KEY_VALUES {
        let repeated = json!([
            { "Name": key, "Values": values_for(key, &web_acl_arn) },
            { "Name": key, "Values": values_for(key, &web_acl_arn) },
        ]);
        for (operation, request) in [
            (
                "ListEvents",
                json!({ "Scope": REGIONAL, "Filters": repeated.clone() }),
            ),
            (
                "ListEventsByWebACL",
                json!({
                    "Scope": REGIONAL,
                    "WebAclArn": &web_acl_arn,
                    "Filters": repeated.clone(),
                }),
            ),
        ] {
            let case = format!("{operation} with {key} twice");
            let body = waf
                .refused(operation, request, INVALID_PARAMETER, &case)
                .await;
            assert_eq!(
                error_message(&body),
                format!("Duplicate event filter name: {}", spelled(key)),
                "case {case:?}: the refusal must name the duplicated key, got {body}"
            );
        }
    }

    // The contrast rows: one filter per key — the same keys, each written once — is a
    // narrowing and not a refusal, so the rule turns on the repetition alone.
    let distinct: Vec<Value> = EVENT_FILTER_KEY_VALUES
        .iter()
        .map(|key| json!({ "Name": key, "Values": values_for(key, &web_acl_arn) }))
        .collect();
    for (operation, request) in [
        (
            "ListEvents",
            json!({ "Scope": REGIONAL, "Filters": &distinct }),
        ),
        (
            "ListEventsByWebACL",
            json!({
                "Scope": REGIONAL,
                "WebAclArn": &web_acl_arn,
                "Filters": &distinct,
            }),
        ),
    ] {
        let page = waf.ok(operation, request).await;
        assert_eq!(
            page["Events"],
            json!([]),
            "case {operation:?} with distinct filter names: expected the empty page a quiet \
             web ACL answers, got {page}"
        );
    }
}
