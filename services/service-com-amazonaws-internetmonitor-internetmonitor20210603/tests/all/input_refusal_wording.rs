// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the words this service refuses a request on its INPUT with.
//!
//! The rule under test: a request this service will not serve because of a value it carries
//! is answered with the error shape the refused operation models for that failure and with
//! the sentence AWS words that class of failure in — never with one canned code and sentence
//! for every input failure. Four families of that rule are pinned here, each over a SET of
//! inputs rather than one recorded request:
//!
//! 1. an identifier the request URI ADDRESSES a resource by that no resource could carry —
//!    a health event's id outside the pattern its model publishes — is the
//!    `ValidationException` the operations reached through that URI model, stating the
//!    class of the failure;
//! 2. a page size outside the range a listing's page-size member publishes is that
//!    listing's own `ValidationException`, naming the page size and the bound it broke;
//! 3. a `ResourceArn` the tag plane cannot read as an ARN is that layer's
//!    `BadRequestException`, stating that the value is no ARN — told apart from an ARN that
//!    reads correctly and names no resource, which stays the not-found condition;
//! 4. a key a removal names that the model's tag-key list or tag-key shape does not admit is
//!    reported in AWS's counted constraint report, at the member the tagging layer names the
//!    removal's keys by — and a parameter the operation requires in the query string but the
//!    request names no value for is the incomplete request it is.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator binary
//! mounts, so the routing table, the refusal layers, the boundary validator and the wire
//! envelope are exercised the way a client exercises them.
//!
//! The harness (`emulator`, `call`, `label`, `create_monitor`, `expected_arn`, `error_code`,
//! `error_message`) lives in `crate::monitor_lifecycle` and is reused here rather than copied.

use serde_json::{json, Value};
use service_com_amazonaws_internetmonitor_internetmonitor20210603::state::{
    page_size_above_maximum_message, page_size_below_minimum_message,
    INVALID_HEALTH_EVENT_ID_MESSAGE, TAGGED_RESOURCE_NOT_FOUND_MESSAGE,
};
use service_common::tagging_refusal::TAG_BAD_REQUEST_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::monitor_lifecycle::{
    call, create_monitor, emulator, error_code, error_message, expected_arn, label, REGION,
};

/// The modelled bounds of the page size the monitor-side listings publish
/// (`smithy_query(query="shape",shape="MaxResults")` — `@range` 1..25).
const PAGE_SIZE_MIN: i64 = 1;
/// See [`PAGE_SIZE_MIN`].
const PAGE_SIZE_MAX: i64 = 25;

/// The modelled bounds a tag key and the list of them publish
/// (`smithy_query(query="shape",shape="TagKeys,TagKey")` — the list `@length` 0..200, its
/// member `@length` 1..128).
const TAG_KEYS_MAX: usize = 200;
/// See [`TAG_KEYS_MAX`].
const TAG_KEY_MAX: usize = 128;

/// Send one refused request and assert the status, the error code and the message it
/// carries.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: (u16, &str, &str),
) {
    let (status, answered) = call(router, method, path, body).await;
    let (status_expected, code, message) = expected;
    assert_eq!(
        status, status_expected,
        "case {case:?}: expected {status_expected}, got {status} with {answered}"
    );
    assert_eq!(
        error_code(&answered),
        code,
        "case {case:?}: expected error code {code:?}, got {answered}"
    );
    assert_eq!(
        error_message(&answered),
        message,
        "case {case:?}: expected message {message:?}, got {answered}"
    );
    // This service names the exception in the body's `code` member too, which is what a
    // client branches on; the two must agree.
    assert_eq!(
        answered["code"],
        json!(code),
        "case {case:?}: the code member must name the same exception, got {answered}"
    );
}

// ---------------------------------------------------------------------------------------
// 1: a health event's id outside the pattern its model publishes
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_health_event_id_outside_the_pattern_answers_validation_exception() {
    let router = emulator();
    create_monitor(&router, json!({ "MonitorName": "event-monitor" })).await;

    // The rows vary the id along what the rule generalises over: which character outside the
    // published pattern (`^[a-zA-Z0-9/_.-]+$`) it carries, where in the id it sits, and
    // whether a client has to percent-escape it to put it in a path segment at all.
    for event_id in [
        "AWS-event~1",
        "AWS event 1",
        "AWS:event:1",
        "AWS+event+1",
        "AWS-événement",
        "~",
        "AWS-event-1,AWS-event-2",
    ] {
        assert_refused(
            &router,
            &format!("GetHealthEvent for {event_id:?}"),
            "GET",
            &format!(
                "/v20210603/Monitors/event-monitor/HealthEvents/{}",
                label(event_id)
            ),
            None,
            (400, "ValidationException", INVALID_HEALTH_EVENT_ID_MESSAGE),
        )
        .await;
    }
}

#[tokio::test]
async fn an_addressable_health_event_id_is_not_refused_as_unaddressable() {
    let router = emulator();
    create_monitor(&router, json!({ "MonitorName": "event-monitor" })).await;

    // Every character class the published pattern DOES admit — the slash among them, which
    // the narrower internet-event pattern does not — at both ends of the published length
    // range. Each of these ids addresses a health event, so the read answers in terms of THAT
    // event: nothing recorded one, which is the condition the handler reports.
    for event_id in [
        "AWS-event-1".to_string(),
        "AWS/event/1".to_string(),
        "aws_event.1-2".to_string(),
        "x".to_string(),
        "e".repeat(255),
    ] {
        let (status, answered) = call(
            &router,
            "GET",
            &format!(
                "/v20210603/Monitors/event-monitor/HealthEvents/{}",
                label(&event_id)
            ),
            None,
        )
        .await;
        assert_ne!(
            error_message(&answered),
            INVALID_HEALTH_EVENT_ID_MESSAGE,
            "case {event_id:?}: an addressable id must not be refused as unaddressable, got \
             {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {event_id:?}: an addressable id that names nothing is reported by the \
             handler, got {status} with {answered}"
        );
    }

    // A monitor the URI cannot address is refused on the MONITOR, not on the event, since
    // the resource a path addresses the event THROUGH is read first.
    let (_, answered) = call(
        &router,
        "GET",
        &format!(
            "/v20210603/Monitors/{}/HealthEvents/{}",
            label("event~monitor"),
            label("AWS-event~1")
        ),
        None,
    )
    .await;
    assert_eq!(
        error_message(&answered),
        "Monitor name contains invalid characters",
        "a request addressing neither resource is refused on the outer one, got {answered}"
    );
}

// ---------------------------------------------------------------------------------------
// 2: a page size outside the range a listing publishes
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_page_size_outside_the_published_range_states_the_bound_it_broke() {
    let router = emulator();
    create_monitor(&router, json!({ "MonitorName": "paged-monitor" })).await;

    let above = page_size_above_maximum_message(PAGE_SIZE_MAX);
    let below = page_size_below_minimum_message(PAGE_SIZE_MIN);
    // Both listings whose page size targets the model's `MaxResults` shape, so the rule is
    // pinned over every operation it covers rather than over the one that was recorded.
    for (listing, path) in [
        ("ListMonitors", "/v20210603/Monitors"),
        (
            "ListHealthEvents",
            "/v20210603/Monitors/paged-monitor/HealthEvents",
        ),
    ] {
        // (case, the page size the request names, the sentence it earns)
        for (case, size, expected) in [
            ("one past the published maximum", "26", Some(&above)),
            ("far past the published maximum", "1000", Some(&above)),
            ("one below the published minimum", "0", Some(&below)),
            ("a negative page size", "-5", Some(&below)),
            ("at the published maximum", "25", None),
            ("at the published minimum", "1", None),
            ("inside the range", "7", None),
        ] {
            let uri = format!("{path}?MaxResults={size}");
            match expected {
                Some(message) => {
                    assert_refused(
                        &router,
                        &format!("{listing}, {case}"),
                        "GET",
                        &uri,
                        None,
                        (400, "ValidationException", message),
                    )
                    .await;
                }
                None => {
                    let (status, answered) = call(&router, "GET", &uri, None).await;
                    assert_eq!(
                        status, 200,
                        "case {listing}, {case}: a page size the listing admits must be \
                         served, got {status} with {answered}"
                    );
                }
            }
        }
    }

    // The sentences name the page size and the modelled bound, and neither echoes the size
    // the request carried.
    assert_eq!(above, "PageSize must be less than or equal to 25");
    assert_eq!(below, "PageSize must be greater than 0");
}

// ---------------------------------------------------------------------------------------
// 3: a ResourceArn the tag plane cannot read as an ARN
// ---------------------------------------------------------------------------------------

/// The three operations of the tag plane, each on the ARN `arn`.
fn tagging_operations(arn: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let path = format!("/tags/{}", label(arn));
    vec![
        ("ListTagsForResource", "GET", path.clone(), None),
        (
            "TagResource",
            "POST",
            path.clone(),
            Some(json!({ "Tags": { "Env": "prod" } })),
        ),
        (
            "UntagResource",
            "DELETE",
            format!("{path}?tagKeys=Env"),
            None,
        ),
    ]
}

#[tokio::test]
async fn a_resource_arn_that_is_no_arn_is_refused_as_a_bad_request() {
    let router = emulator();
    create_monitor(&router, json!({ "MonitorName": "tagged-monitor" })).await;

    // The rows vary the value along what the rule generalises over: how much of an ARN's
    // shape it has (none of it, the prefix alone, the prefix with some fields, every field
    // but the resource), which field is empty, and whether it is some other kind of
    // identifier altogether.
    for value in [
        "not-an-arn",
        "tagged-monitor",
        "arn:",
        "arn:aws",
        "arn:aws:internetmonitor:us-east-1:000000000000:",
        "arn::internetmonitor:us-east-1:000000000000:monitor/tagged-monitor",
        "arn:aws::us-east-1:000000000000:monitor/tagged-monitor",
        "ARN:aws:internetmonitor:us-east-1:000000000000:monitor/tagged-monitor",
        "https://example.com/monitor/tagged-monitor",
    ] {
        for (operation, method, path, body) in tagging_operations(value) {
            assert_refused(
                &router,
                &format!("{operation} for {value:?}"),
                method,
                &path,
                body,
                (400, "BadRequestException", TAG_BAD_REQUEST_MESSAGE),
            )
            .await;
        }
    }

    // An ARN that READS correctly and names no resource of this account is a different
    // claim about the request: the lookup misses, which is the not-found condition.
    for arn in [
        expected_arn(REGION, "no-such-monitor"),
        "arn:aws:ec2:us-east-1:000000000000:vpc/vpc-aaaa0001".to_string(),
        "arn:aws:internetmonitor:us-east-1::monitor/tagged-monitor".to_string(),
    ] {
        for (operation, method, path, body) in tagging_operations(&arn) {
            assert_refused(
                &router,
                &format!("{operation} for {arn:?}"),
                method,
                &path,
                body,
                (404, "NotFoundException", TAGGED_RESOURCE_NOT_FOUND_MESSAGE),
            )
            .await;
        }
    }

    // And the monitor that IS held is still tagged and read through the same plane, so the
    // refusal stands between a malformed ARN and the lookup rather than in front of both.
    let held = expected_arn(REGION, "tagged-monitor");
    let (status, listed) = call(&router, "GET", &format!("/tags/{}", label(&held)), None).await;
    assert_eq!(
        status, 200,
        "the held monitor's tags: expected 200, got {status} with {listed}"
    );
}

// ---------------------------------------------------------------------------------------
// 4: the keys a removal names
// ---------------------------------------------------------------------------------------

/// `DELETE /tags/{ResourceArn}?tagKeys=…`, as an SDK writes this operation on the wire.
fn untag_path<K: AsRef<str>>(arn: &str, keys: &[K]) -> String {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", label(key.as_ref())))
        .collect::<Vec<_>>()
        .join("&");
    format!("/tags/{}?{query}", label(arn))
}

/// The report AWS states for the keys `quoted` of a removal, spelled out here rather than
/// built from the code under test: the counted frame, the member the tagging layer names the
/// removal's keys by, and the key shape's whole declared requirement set.
fn element_report(quoted: &[&str]) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at 'removedTagKeys' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must have length less than or \
         equal to {TAG_KEY_MAX}, Member must have length greater than or equal to 1]",
        quoted.join(", ")
    )
}

#[tokio::test]
async fn a_removal_key_the_model_does_not_admit_is_reported_at_the_removal_member() {
    let router = emulator();
    let arn = create_monitor(
        &router,
        json!({ "MonitorName": "untag-reported", "Tags": { "Env": "dev", "Team": "net" } }),
    )
    .await;

    let too_long = "k".repeat(TAG_KEY_MAX + 1);
    let far_too_long = "k".repeat(TAG_KEY_MAX * 3);
    // A value longer than the framework echoes whole is quoted already elided: a caller
    // controls its length, so the clause carries a prefix and the length it stood for.
    let elided = format!(
        "{}... [{} bytes]",
        "k".repeat(256),
        far_too_long.len()
    );
    let many: Vec<String> = (0..=TAG_KEYS_MAX)
        .map(|index| format!("key-{index:04}"))
        .collect();
    let many_named: Vec<&str> = many.iter().map(String::as_str).collect();

    // (case, the keys the removal names, the report it earns)
    let cases: Vec<(String, Vec<String>, String)> = vec![
        (
            "one key past the key maximum".to_string(),
            vec![too_long.clone()],
            element_report(&[too_long.as_str()]),
        ),
        (
            "a key far past the key maximum".to_string(),
            vec![far_too_long.clone()],
            element_report(&[elided.as_str()]),
        ),
        (
            "an over-long key beside admitted ones".to_string(),
            vec!["Env".to_string(), too_long.clone(), "Team".to_string()],
            element_report(&[too_long.as_str()]),
        ),
        (
            "one key past the number the list admits".to_string(),
            many.clone(),
            format!(
                "1 validation error detected: Value '[{}]' at 'removedTagKeys' failed to \
                 satisfy constraint: Member must have length less than or equal to \
                 {TAG_KEYS_MAX}",
                many_named.join(", ")
            ),
        ),
    ];

    for (case, keys, report) in cases {
        assert_refused(
            &router,
            &case,
            "DELETE",
            &untag_path(&arn, &keys),
            None,
            (400, "BadRequestException", report.as_str()),
        )
        .await;
    }

    // Every refused removal removed nothing.
    let (status, listed) = call(&router, "GET", &format!("/tags/{}", label(&arn)), None).await;
    assert_eq!(
        status, 200,
        "ListTagsForResource expected 200, got {status} with {listed}"
    );
    assert_eq!(
        listed["Tags"],
        json!({ "Env": "dev", "Team": "net" }),
        "a refused removal must change nothing, got {listed}"
    );

    // Keys the model admits are served: a key at the published maximum length, and as many
    // keys as the list admits in one call.
    let admitted: Vec<(&str, Vec<String>)> = vec![
        (
            "a key at the published maximum length",
            vec!["k".repeat(TAG_KEY_MAX)],
        ),
        (
            "as many keys as the list admits",
            many_named[..TAG_KEYS_MAX]
                .iter()
                .map(|key| (*key).to_string())
                .collect(),
        ),
    ];
    for (case, keys) in admitted {
        let (status, answered) = call(&router, "DELETE", &untag_path(&arn, &keys), None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: a removal the model admits must be served, got {status} with \
             {answered}"
        );
    }
}

#[tokio::test]
async fn a_required_query_parameter_naming_no_value_is_refused_as_incomplete() {
    let router = emulator();
    let arn = create_monitor(
        &router,
        json!({ "MonitorName": "untag-valueless", "Tags": { "Env": "dev", "Team": "net" } }),
    )
    .await;
    let path = format!("/tags/{}", label(&arn));

    // An occurrence of the required parameter that names nothing supplies no key, so a
    // request left naming none of them is the incomplete request it is. The rows span the
    // forms such an occurrence takes.
    for (case, query) in [
        ("an empty value", "?tagKeys="),
        ("the bare name", "?tagKeys"),
        ("two empty values", "?tagKeys=&tagKeys="),
        ("an empty value beside another parameter", "?tagKeys=&other=1"),
    ] {
        assert_refused(
            &router,
            case,
            "DELETE",
            &format!("{path}{query}"),
            None,
            (
                400,
                "BadRequestException",
                "Missing required request parameters: [tagKeys]",
            ),
        )
        .await;
    }

    // A request naming a real key beside an empty occurrence names exactly that key, so the
    // removal is served and removes it alone.
    let (status, answered) = call(
        &router,
        "DELETE",
        &format!("{path}?tagKeys=&tagKeys=Env"),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "a named key beside an empty occurrence must be served, got {status} with {answered}"
    );
    let (_, listed) = call(&router, "GET", &path, None).await;
    assert_eq!(
        listed["Tags"],
        json!({ "Team": "net" }),
        "exactly the named key must be removed, got {listed}"
    );
}
