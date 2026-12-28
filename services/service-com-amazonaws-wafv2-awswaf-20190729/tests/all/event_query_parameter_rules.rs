// SPDX-License-Identifier: CC0-1.0

//! What WAF's API-security event queries judge about their own parameters, BEFORE they
//! report anything — `ListEvents`, `ListEventsByWebACL` and `ListEventActors`, end to end
//! over the wire.
//!
//! The rules this suite pins, each over a TABLE spanning its class rather than over the
//! one request that exposed it:
//!
//! 1. A `TimeWindow` is "the time range for the events to return", so a window whose
//!    `EndTime` precedes its `StartTime` names no range and is refused with the rule it
//!    broke as the whole message; one that is longer than the year the member documents
//!    ("the time window can't be longer than one year") is refused with its own rule. A
//!    window whose ends coincide, and one exactly as long as the bound, are ranges and
//!    are reported over.
//! 2. `EVENT_CATEGORY` "- Filter by event category. The only supported filter value is
//!    API_SECURITY" (`EventFilter$Name`, and `EventCategory` declares that single value),
//!    so a request filtering on any other category is refused rather than answered with
//!    the silence of an empty page. `RESOURCE_ARN` carries no such value set — any
//!    protected resource may simply have no events — so it narrows.
//! 3. A `NextMarker` is handed out BY a listing, and "is valid only for a request with the
//!    same TimeWindow, Filters, SortBy, and SortOrder settings as the request that
//!    returned it", so one naming no position of the sequence asked about is refused as
//!    not valid for this request.
//! 4. A request addressing a web ACL BY ARN has that ARN judged against the `Scope` it
//!    names BEFORE the scope is judged against the endpoint the request reached: the ARN
//!    carries the namespace, so an ARN of another namespace is reported as the ARN
//!    (`Field` RESOURCE_ARN, `Parameter` the ARN) and not as the scope. The contrast row
//!    is an ARN that DOES belong to the namespace the request named: then what is wrong is
//!    the endpoint, and the scope is what is reported.
//! 5. The by-web-ACL listing reports what WAF's analysis recorded under the ARN it is
//!    given; an ARN it recorded nothing under — a quiet web ACL, and equally one nothing
//!    created — has no events in the window, which is the empty `Events` list the output
//!    declares (required, `length 0..100`).
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{self, MAX_EVENT_WINDOW_MILLIS};

use crate::parameter_validation::{error_code, error_message};
use crate::web_acl_lifecycle::{visibility, Waf, CLOUDFRONT_ENDPOINT_REGION, TEST_REGION};

/// The two `Scope` values the model declares
/// (`smithy_query(query="shape",shape="Scope")` → `CLOUDFRONT`, `REGIONAL`).
const REGIONAL: &str = "REGIONAL";
/// See [`REGIONAL`].
const CLOUDFRONT: &str = "CLOUDFRONT";

/// The error code every refusal below carries: the one parameter failure all three
/// queries bind (`smithy_query(query="operation",operation="ListEvents")`).
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// The sentences WAF answers these parameters with, spelled out here independently of the
/// service's own constants, so this suite pins the text and not merely its reuse.
const END_BEFORE_START: &str = "TimeWindow EndTime must not be before StartTime.";
/// See [`END_BEFORE_START`].
const WINDOW_TOO_LONG: &str = "TimeWindow must not span more than 1 year.";
/// See [`END_BEFORE_START`].
const CATEGORY_ONLY_API_SECURITY: &str = "EVENT_CATEGORY supports only API_SECURITY.";
/// See [`END_BEFORE_START`].
const MARKER_NOT_VALID: &str = "NextMarker is not valid for this request.";

/// The `ParameterExceptionField` value naming a resource ARN, and the `Reason` WAF
/// carries for an ARN it will not accept.
const FIELD_RESOURCE_ARN: &str = "RESOURCE_ARN";
/// See [`FIELD_RESOURCE_ARN`].
const FIELD_SCOPE_VALUE: &str = "SCOPE_VALUE";
/// See [`FIELD_RESOURCE_ARN`].
const ARN_NOT_VALID: &str = "The ARN isn't valid. A valid ARN begins with arn: and includes \
     other information separated by colons or slashes.";
/// See [`FIELD_RESOURCE_ARN`].
const SCOPE_NOT_VALID: &str = "The scope is not valid.";

/// An `EntityId`-shaped id (`^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$`) nothing here
/// minted, for the references that name no stored resource.
const ABSENT_ID: &str = "00000000-0000-4000-8000-000000000000";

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

/// A wafv2 resource ARN of the SAME namespace as `arn` — the same partition, region,
/// account and `global`/`regional` segment — naming a `kind` resource called `name` that
/// nothing created. The layout is the one every wafv2 resource ARN carries:
/// `arn:<partition>:wafv2:<region>:<account>:<global|regional>/<kind>/<name>/<id>`.
fn absent_sibling_of(arn: &str, kind: &str, name: &str) -> String {
    let (namespace, _) = arn
        .split_once('/')
        .expect("a wafv2 resource ARN carries a resource part");
    format!("{namespace}/{kind}/{name}/{ABSENT_ID}")
}

/// A `TimeWindow` of the two epoch-millisecond instants `from` and `to`, written the way
/// the wire carries a `Timestamp`: epoch seconds.
fn window(from: i64, to: i64) -> Value {
    json!({
        "StartTime": from as f64 / 1_000.0,
        "EndTime": to as f64 / 1_000.0,
    })
}

/// A whole second an hour ahead of the call, so every window below is a round number of
/// seconds and no row depends on where the call fell inside a second, nor on how fast the
/// host runs.
fn window_end() -> i64 {
    (state::now_millis().div_euclid(1_000) + 3_600) * 1_000
}

/// Every query that takes a `TimeWindow`, as the request that sends it `time_window`:
/// the account-wide listing, the by-web-ACL listing (whose `TimeWindow` is optional, like
/// the first) and the actor listing (whose `TimeWindow` is `@required`).
fn window_queries(time_window: &Value, web_acl_arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "ListEvents",
            json!({ "Scope": REGIONAL, "TimeWindow": time_window }),
        ),
        (
            "ListEventsByWebACL",
            json!({
                "Scope": REGIONAL,
                "WebAclArn": web_acl_arn,
                "TimeWindow": time_window,
            }),
        ),
        (
            "ListEventActors",
            json!({ "Scope": REGIONAL, "TimeWindow": time_window }),
        ),
    ]
}

/// The refusal `operation` answers `body` with: its message, asserted to be the modelled
/// parameter failure.
async fn refusal_message(waf: &Waf, operation: &str, body: Value, case: &str) -> String {
    let refusal = waf.refused(operation, body, INVALID_PARAMETER, case).await;
    error_message(&refusal)
}

/// Rule 1, the ordering half: every event query refuses a window whose end precedes its
/// start, and reports over one whose ends coincide.
#[tokio::test]
async fn a_window_whose_end_precedes_its_start_is_refused_by_every_event_query() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "window-ordering").await;
    let end = window_end();

    // The rows differ along HOW FAR the end falls before the start — one second, one day,
    // one year — so the rule turns on the ordering and not on a magnitude.
    for (case, reversed) in [
        ("one second reversed", window(end, end - 1_000)),
        ("one day reversed", window(end, end - 86_400_000)),
        (
            "a whole year reversed",
            window(end, end - MAX_EVENT_WINDOW_MILLIS),
        ),
    ] {
        for (operation, body) in window_queries(&reversed, &web_acl_arn) {
            let case = format!("{operation} with a window {case}");
            let message = refusal_message(&waf, operation, body, &case).await;
            assert_eq!(
                message, END_BEFORE_START,
                "case {case:?}: expected {END_BEFORE_START:?}, got {message:?}"
            );
        }
    }

    // The boundary: a window whose ends coincide IS a range — the instant it names — so
    // it is reported over rather than refused.
    let coincident = window(end, end);
    for (operation, body) in window_queries(&coincident, &web_acl_arn) {
        let case = format!("{operation} with a window whose ends coincide");
        let answered = waf.ok(operation, body).await;
        let listed = if operation == "ListEventActors" {
            &answered["EventActors"]
        } else {
            &answered["Events"]
        };
        assert_eq!(
            listed,
            &json!([]),
            "case {case:?}: expected an empty page over an instant with no traffic, got \
             {answered}"
        );
    }
}

/// Rule 1, the span half: a window longer than the documented year is refused with the
/// rule it broke, and one exactly as long as the bound is reported over.
#[tokio::test]
async fn a_window_longer_than_a_year_is_refused_with_the_rule_it_broke() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "window-span").await;
    let end = window_end();

    // One second past the bound, and far past it: the rule turns on the bound itself.
    for (case, span) in [
        ("one second over the bound", MAX_EVENT_WINDOW_MILLIS + 1_000),
        ("two years", 2 * MAX_EVENT_WINDOW_MILLIS),
    ] {
        let over = window(end - span, end);
        for (operation, body) in window_queries(&over, &web_acl_arn) {
            let case = format!("{operation} with a window of {case}");
            let message = refusal_message(&waf, operation, body, &case).await;
            assert_eq!(
                message, WINDOW_TOO_LONG,
                "case {case:?}: expected {WINDOW_TOO_LONG:?}, got {message:?}"
            );
        }
    }

    // Exactly the published bound is accepted, which is what makes the rows above about
    // the bound and not about long windows in general.
    let at_the_bound = window(end - MAX_EVENT_WINDOW_MILLIS, end);
    for (operation, body) in window_queries(&at_the_bound, &web_acl_arn) {
        let case = format!("{operation} with a window of exactly the longest span allowed");
        let answered = waf.ok(operation, body).await;
        assert!(
            answered.get("NextMarker").is_none(),
            "case {case:?}: an empty page resumes from nothing, got {answered}"
        );
    }
}

/// Rule 2: the one event category these queries serve is the one the model declares.
#[tokio::test]
async fn an_event_category_filter_names_only_the_category_waf_serves() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "category-filter").await;

    // The rows differ along WHICH values the filter names: one unsupported value, an
    // unsupported value beside the supported one, the supported value in another case,
    // and a value of the OTHER filter key's vocabulary.
    for (case, values) in [
        ("one category WAF does not serve", json!(["BOT_CONTROL"])),
        (
            "an unsupported category beside the supported one",
            json!(["API_SECURITY", "DDOS"]),
        ),
        ("the supported category miscased", json!(["api_security"])),
        ("a resource ARN sent as a category", json!([&web_acl_arn])),
    ] {
        for (operation, body) in [
            (
                "ListEvents",
                json!({
                    "Scope": REGIONAL,
                    "Filters": [{ "Name": "EVENT_CATEGORY", "Values": values }],
                }),
            ),
            (
                "ListEventsByWebACL",
                json!({
                    "Scope": REGIONAL,
                    "WebAclArn": &web_acl_arn,
                    "Filters": [{ "Name": "EVENT_CATEGORY", "Values": values }],
                }),
            ),
        ] {
            let case = format!("{operation} filtering on {case}");
            let message = refusal_message(&waf, operation, body, &case).await;
            assert_eq!(
                message, CATEGORY_ONLY_API_SECURITY,
                "case {case:?}: expected {CATEGORY_ONLY_API_SECURITY:?}, got {message:?}"
            );
        }
    }

    // The contrast: the category WAF serves is accepted, and the other filter key narrows
    // by values of its own rather than being judged against a value set.
    for (case, filters) in [
        (
            "the one category WAF serves",
            json!([{ "Name": "EVENT_CATEGORY", "Values": ["API_SECURITY"] }]),
        ),
        (
            "a protected resource that has no events",
            json!([{
                "Name": "RESOURCE_ARN",
                "Values": [format!("arn:aws:apigateway:{TEST_REGION}::/restapis/abc/stages/quiet")],
            }]),
        ),
        (
            "both keys at once",
            json!([
                { "Name": "EVENT_CATEGORY", "Values": ["API_SECURITY"] },
                { "Name": "RESOURCE_ARN", "Values": [format!(
                    "arn:aws:apigateway:{TEST_REGION}::/restapis/abc/stages/quiet"
                )] },
            ]),
        ),
    ] {
        let answered = waf
            .ok(
                "ListEvents",
                json!({ "Scope": REGIONAL, "Filters": filters }),
            )
            .await;
        assert_eq!(
            answered["Events"],
            json!([]),
            "case {case:?}: expected a filter WAF accepts to narrow rather than refuse, \
             got {answered}"
        );
    }
}

/// Rule 3: a marker naming no position of the sequence asked about is not valid for the
/// request that sent it.
#[tokio::test]
async fn a_marker_naming_no_position_is_refused_as_not_valid_for_the_request() {
    let waf = Waf::new();
    let web_acl_arn = create_web_acl(&waf, REGIONAL, "marker").await;
    let end = window_end();
    let surrounding = window(end - 3_600_000, end);

    // The rows differ along what the marker LOOKS like: a value of no particular form, an
    // id-shaped value nothing minted, and a web ACL ARN. None of them names a position.
    for (case, marker) in [
        ("a value of no particular form", "nothing-issued-this".to_string()),
        ("an id-shaped value nothing minted", ABSENT_ID.to_string()),
        ("a resource ARN", web_acl_arn.clone()),
    ] {
        for (operation, mut body) in window_queries(&surrounding, &web_acl_arn) {
            body["NextMarker"] = json!(marker);
            let case = format!("{operation} resuming from {case}");
            let message = refusal_message(&waf, operation, body, &case).await;
            assert_eq!(
                message, MARKER_NOT_VALID,
                "case {case:?}: expected {MARKER_NOT_VALID:?}, got {message:?}"
            );
        }
    }
}

/// Rule 4: the web ACL ARN is judged against the requested scope before the scope is
/// judged against the endpoint, and it is the ARN that is reported.
#[tokio::test]
async fn the_web_acl_arn_is_judged_against_the_scope_before_the_endpoint_is() {
    let waf = Waf::new();
    let regional_arn = create_web_acl(&waf, REGIONAL, "arn-order-regional").await;
    let global_arn = create_web_acl(&waf, CLOUDFRONT, "arn-order-global").await;
    let ip_set_arn = absent_sibling_of(&regional_arn, "ipset", "arn-order-ipset");

    // `(case, the endpoint the call is made from, the scope it names, the ARN it sends)`
    // — the rows span the ARN's namespace, the ARN's resource kind, and whether the
    // endpoint serves the scope at all.
    for (case, region, scope, arn) in [
        (
            "a regional ARN under the global scope, from an endpoint that does not serve \
             it",
            TEST_REGION,
            CLOUDFRONT,
            &regional_arn,
        ),
        (
            "a regional ARN under the global scope, from the endpoint that serves it",
            CLOUDFRONT_ENDPOINT_REGION,
            CLOUDFRONT,
            &regional_arn,
        ),
        (
            "a global ARN under the regional scope",
            TEST_REGION,
            REGIONAL,
            &global_arn,
        ),
        (
            "an ARN of another resource kind",
            TEST_REGION,
            REGIONAL,
            &ip_set_arn,
        ),
    ] {
        let (status, body) = waf
            .call_from(
                region,
                "ListEventsByWebACL",
                json!({ "Scope": scope, "WebAclArn": arn }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the ARN refusal, got status {status} and body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {body}"
        );
        assert_eq!(
            (
                body["Field"].as_str(),
                body["Parameter"].as_str(),
                body["Reason"].as_str(),
            ),
            (
                Some(FIELD_RESOURCE_ARN),
                Some(arn.as_str()),
                Some(ARN_NOT_VALID),
            ),
            "case {case:?}: expected the ARN reported under {FIELD_RESOURCE_ARN}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("Error reason: {ARN_NOT_VALID}, field: {FIELD_RESOURCE_ARN}, parameter: {arn}"),
            "case {case:?}: expected the message composed from those three, got {body}"
        );
    }

    // The contrast: an ARN that DOES belong to the namespace the request named leaves
    // nothing wrong with the ARN, so what is reported is the scope this endpoint cannot
    // act in.
    let (status, body) = waf
        .call_from(
            TEST_REGION,
            "ListEventsByWebACL",
            json!({ "Scope": CLOUDFRONT, "WebAclArn": &global_arn }),
        )
        .await;
    assert_eq!(
        status, 400,
        "expected the scope refusal, got status {status} and body {body}"
    );
    assert_eq!(
        (
            body["Field"].as_str(),
            body["Parameter"].as_str(),
            body["Reason"].as_str(),
        ),
        (
            Some(FIELD_SCOPE_VALUE),
            Some(CLOUDFRONT),
            Some(SCOPE_NOT_VALID),
        ),
        "expected the scope reported under {FIELD_SCOPE_VALUE} for an ARN of its own \
         namespace, got {body}"
    );
}

/// Rule 5: a web ACL ARN WAF recorded no events under is answered with the empty page the
/// output declares, not with a refusal.
#[tokio::test]
async fn a_web_acl_with_no_events_in_the_window_is_answered_with_an_empty_page() {
    let waf = Waf::new();
    let quiet_arn = create_web_acl(&waf, REGIONAL, "quiet").await;
    let end = window_end();

    // The rows differ along WHY nothing was recorded under the ARN: a web ACL that exists
    // and saw no traffic, one that saw none in the window asked about, and an ARN of this
    // namespace that names no web ACL at all.
    for (case, arn, time_window) in [
        (
            "a web ACL that has seen no traffic",
            quiet_arn.clone(),
            window(end - 3_600_000, end),
        ),
        (
            "a window that ended a year ago",
            quiet_arn.clone(),
            window(
                end - MAX_EVENT_WINDOW_MILLIS - 3_600_000,
                end - MAX_EVENT_WINDOW_MILLIS,
            ),
        ),
        (
            "an in-namespace ARN naming no web ACL at all",
            absent_sibling_of(&quiet_arn, "webacl", "quiet-absent"),
            window(end - 3_600_000, end),
        ),
    ] {
        let answered = waf
            .ok(
                "ListEventsByWebACL",
                json!({
                    "Scope": REGIONAL,
                    "WebAclArn": arn,
                    "TimeWindow": time_window,
                }),
            )
            .await;
        assert_eq!(
            answered["Events"],
            json!([]),
            "case {case:?}: expected the required Events member as an empty list, got \
             {answered}"
        );
        assert!(
            answered.get("NextMarker").is_none(),
            "case {case:?}: an empty page resumes from nothing, got {answered}"
        );
    }
}
