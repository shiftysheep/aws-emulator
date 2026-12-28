// SPDX-License-Identifier: CC0-1.0

//! The media type this service's responses announce.
//!
//! The rule under test: this service's FRONT DOOR announces `application/x-amz-json-1.1` on
//! what it answers — every success about a dashboard the caller stores and every error a
//! handler raises about stored state — while `application/x-amz-json-1.0`, the value the
//! model's `aws.protocols#awsJson1_0` trait implies, stays on what the OTHER announcers answer:
//! the curated AWS-managed catalog's own reports (a read of a curated dashboard, a listing page
//! holding curated references alone), a refusal reporting the REQUEST as invalid, everything
//! the resource-tagging tier answers, an unroutable request, a transport-level failure and the
//! authentication refusal. A client (or a recording proxy) picks its JSON-protocol decoder from
//! that header, so which value a response carries is part of the wire contract.
//!
//! The rows span the LAYER that produced the response (a
//! handler success, a handler's modelled exception about stored state, the boundary
//! validator's refusal, a validation refusal a handler raises because the boundary
//! validator cannot express the constraint, the routing failure rendered before any
//! operation runs — this service's only 501, now that every operation it models is
//! implemented — the transport failure rendered before the request is routed, and the
//! authentication refusal the router renders before this service is asked anything), crossed
//! with the OPERATION family it belongs to. Every row states the media type it expects, so a
//! row that starts announcing another value fails here.
//!
//! A second table spans the other dimension of the front door's own answers: every operation
//! family that door serves, crossed with a success and with the error that operation raises
//! about stored state — the dimension a stamp applied per operation, or per status, would
//! diverge on.
//!
//! A third suite spans the dimension the two dashboard REPORTS add: the dashboards a response
//! reports, which say which tier owns them — every curated catalog entry, a dashboard the
//! account created, and every page of the listing at several page sizes, where a page holding
//! curated references alone is the catalog's and a page holding one of the caller's own is the
//! door's.
//!
//! The REQUEST side stays awsJson1_0: the calls below are sent under
//! `content-type: application/x-amz-json-1.0` (see [`super::dashboard_lifecycle::call`])
//! and every one of them is understood. `tests/all/shared_media_type_rule.rs` varies that
//! header instead, and shows it changes no response.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bcmdashboards_awsbcmdashboardsservice::EmulatedService;

use super::dashboard_lifecycle::{managed_dashboard_arns, ok_call, router};
use super::managed_dashboard_catalog::AWS_MANAGED;
use super::scheduled_report_lifecycle::{source_dashboard, EXECUTION_ROLE_ARN};

/// The media type the model's `awsJson1_0` protocol trait implies, which every response the
/// framework renders in front of this service's front door carries, read from the service's
/// own statement of it rather than spelled here. Requests are sent under it too.
const PROTOCOL_MEDIA_TYPE: &str =
    service_com_amazonaws_bcmdashboards_awsbcmdashboardsservice::service::response_media_type::PROTOCOL_MEDIA_TYPE;

/// The media type this service's FRONT DOOR announces on what it answers, read from the same
/// statement.
const FRONT_DOOR_MEDIA_TYPE: &str =
    service_com_amazonaws_bcmdashboards_awsbcmdashboardsservice::service::response_media_type::ANNOUNCED_MEDIA_TYPE;

/// The SigV4 authorization header the router resolves this service's route key from. The
/// router these tests use has request authentication off, so the signature is never
/// checked — only the credential scope's signing name is read.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20250818/us-east-1/bcm-dashboards/aws4_request, \
     SignedHeaders=host;x-amz-date;x-amz-target, Signature=0000";

/// Call one operation and answer the WHOLE response, headers included — what
/// [`super::dashboard_lifecycle::call`] parses the body out of.
async fn send(
    router: &MultiServiceRouter,
    target: &str,
    body: &Value,
) -> http::Response<Bytes> {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("authorization", AUTHORIZATION)
        .header("host", "bcm-dashboards.us-east-1.amazonaws.com")
        .header("content-type", PROTOCOL_MEDIA_TYPE)
        .header("x-amz-target", format!("AWSBCMDashboardsService.{target}"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    router.dispatch(request).await
}

/// The media type a response announces, as a client reads it.
fn media_type(response: &http::Response<Bytes>) -> String {
    response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<no content-type>")
        .to_string()
}

/// Assert one response: the status it carries, the media type it announces, and that the
/// body under that media type is the JSON document the media type promises.
fn assert_media_type(
    case: &str,
    response: &http::Response<Bytes>,
    expected_status: u16,
    expected_media_type: &str,
) {
    let actual = media_type(response);
    let status = response.status().as_u16();
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected HTTP {expected_status}, got {status} ({actual})"
    );
    assert_eq!(
        actual, expected_media_type,
        "case {case:?}: expected content-type {expected_media_type}, got {actual:?}"
    );
    let parsed: Result<Value, _> = serde_json::from_slice(response.body());
    assert!(
        parsed.is_ok(),
        "case {case:?}: the body under {actual} must be the JSON document that media type \
         promises, got {:?}",
        String::from_utf8_lossy(response.body())
    );
}

/// One call: what produced the response, and what that layer answers with.
struct Case {
    /// What produced the response, and which layer it came from.
    label: &'static str,
    /// The operation named in `X-Amz-Target`.
    operation: &'static str,
    body: Value,
    status: u16,
    /// The media type this response announces.
    media_type: &'static str,
}

/// Every response of a routed request announces the media type of the LAYER that produced it:
/// this service's front door on a handler's success, a handler's error about stored state and
/// every response of the resource-tagging family, and the protocol's own on a refusal that
/// reports the request as invalid.
#[tokio::test]
async fn every_routed_response_announces_the_media_type_of_the_layer_that_answered() {
    let router = router();
    let created = ok_call(
        &router,
        "CreateDashboard",
        &json!({"name": "Media Type Fixture", "widgets": []}),
    )
    .await;
    let arn = created["arn"].as_str().expect("an arn").to_string();
    // A well-formed `DashboardArn` for a dashboard nothing is stored under: the created
    // one with its resource id replaced, so the account id stays the engine's.
    let (prefix, _) = arn.rsplit_once('/').expect("an arn naming a resource");
    let unknown_arn = format!("{prefix}/no-such-dashboard");

    let cases = [
        Case {
            label: "a handler success: a create",
            operation: "CreateDashboard",
            body: json!({"name": "Second Dashboard", "widgets": []}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: a single-resource read",
            operation: "GetDashboard",
            body: json!({"arn": arn}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: a paged listing reporting a dashboard of the account's \
                    own",
            operation: "ListDashboards",
            // Every stored dashboard on one page: the `@range` ceiling `maxResults` declares
            // (min 1 max 100, source: `smithy_query(query="operation",
            // operation="ListDashboards")`), so the page holds the created dashboards beside
            // the curated catalog.
            body: json!({"maxResults": 100}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: an empty listing",
            operation: "ListScheduledReports",
            body: json!({}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: a projected policy document",
            operation: "GetResourcePolicy",
            body: json!({"resourceArn": arn}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: an update",
            operation: "UpdateDashboard",
            body: json!({"arn": arn, "name": "Renamed Dashboard"}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: a dashboard nothing is \
                    stored under",
            operation: "GetDashboard",
            body: json!({"arn": unknown_arn.clone()}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: an update that writes \
                    nothing",
            operation: "UpdateScheduledReport",
            body: json!({
                "arn": "arn:aws:bcm-dashboards::123456789012:scheduled-report/never-created",
                "name": "Renamed Report"
            }),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "the validator, inside the walk: an absent @required member",
            operation: "CreateDashboard",
            body: json!({"widgets": []}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the validator, inside the walk: a page size above the modelled range",
            operation: "ListDashboards",
            // `maxResults` is `@range` min 1 max 100, source:
            // `smithy_query(query="operation", operation="ListDashboards")`.
            body: json!({"maxResults": 101}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the validator, inside the walk: a page size below the modelled range",
            operation: "ListDashboards",
            body: json!({"maxResults": 0}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the validator, inside the walk: an arn outside the modelled pattern",
            operation: "GetDashboard",
            body: json!({"arn": "arn:aws:bcm-dashboards::123456789012:dashboard/NOT-LOWERCASE"}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the validator, raised by a handler: a name the boundary's regular \
                    expression engine cannot refuse",
            operation: "CreateDashboard",
            // `DashboardName` is `@pattern` "no two spaces in a row" — a negative
            // lookahead the boundary validator cannot compile, so the handler refuses it
            // with the same modelled ValidationException. Source:
            // `smithy_query(query="operation", operation="CreateDashboard")`.
            body: json!({"name": "Two  Spaces", "widgets": []}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the validator, raised by a handler: a pagination token this service \
                    never minted",
            operation: "ListDashboards",
            body: json!({"nextToken": "not-a-token-this-service-minted"}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag listing",
            operation: "ListTagsForResource",
            body: json!({"resourceArn": arn}),
            status: 200,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag listing for a resource nothing is stored \
                    under",
            operation: "ListTagsForResource",
            body: json!({"resourceArn": unknown_arn.clone()}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag merge",
            operation: "TagResource",
            body: json!({"resourceArn": arn, "resourceTags": [{"key": "team", "value": "finops"}]}),
            status: 200,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag merge onto a resource nothing is stored under",
            operation: "TagResource",
            body: json!({
                "resourceArn": unknown_arn.clone(),
                "resourceTags": [{"key": "team", "value": "finops"}]
            }),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag removal",
            operation: "UntagResource",
            body: json!({"resourceArn": arn, "resourceTagKeys": ["team"]}),
            status: 200,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag removal naming no key the resource carries",
            operation: "UntagResource",
            body: json!({"resourceArn": arn, "resourceTagKeys": ["never-set"]}),
            status: 200,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        Case {
            label: "the tagging family: a tag listing whose arn is outside the modelled \
                    pattern",
            operation: "ListTagsForResource",
            body: json!({"resourceArn": "arn:aws:bcm-dashboards::123456789012:dashboard/NOT-LOWERCASE"}),
            status: 400,
            media_type: PROTOCOL_MEDIA_TYPE,
        },
        // Last: it removes the fixture the rows above read.
        Case {
            label: "a handler success: a delete",
            operation: "DeleteDashboard",
            body: json!({"arn": arn}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
    ];

    for case in &cases {
        let response = send(&router, case.operation, &case.body).await;
        assert_media_type(case.label, &response, case.status, case.media_type);
    }
}

/// The front door's own value is announced on EVERY operation family it serves and on BOTH
/// statuses its answers carry: the rows below cross the scheduled-report family and the
/// dashboard write and policy paths with a success and with the error each raises about
/// stored state, so a value that holds only on the operations one recording exercised fails
/// here.
///
/// The table above spans the LAYER that answered; this one spans the OPERATION and the
/// STATUS, which is the dimension a per-operation stamp would diverge on.
#[tokio::test]
async fn every_front_door_operation_announces_it_on_a_success_and_on_an_error_about_stored_state() {
    let router = router();
    let (dashboard_arn, widget_id) = source_dashboard(&router, "Media Type Report Source").await;
    // A well-formed `DashboardArn` for a dashboard nothing is stored under: the created
    // one with its resource id replaced, so the account id stays the engine's.
    let (prefix, _) = dashboard_arn
        .rsplit_once('/')
        .expect("an arn naming a resource");
    let unknown_dashboard = format!("{prefix}/no-such-dashboard");
    // A well-formed `ScheduledReportArn` (pattern
    // `^arn:aws[-a-z0-9]*:bcm-dashboards::[0-9]{12}:scheduled-report/(\*|[-a-z0-9]+)$`,
    // source: `smithy_query(query="operation",operation="GetScheduledReport")`) that no
    // report in this store is keyed by.
    let unknown_report = "arn:aws:bcm-dashboards::123456789012:scheduled-report/never-created";

    // The create is a row of its own as well as the fixture the rows below address.
    let created = send(
        &router,
        "CreateScheduledReport",
        &json!({"scheduledReport": {
            "name": "Media Type Report",
            "dashboardArn": dashboard_arn,
            "scheduledReportExecutionRoleArn": EXECUTION_ROLE_ARN,
            "scheduleConfig": {"scheduleExpression": "cron(0 8 1 * ? *)"},
            "widgetIds": [widget_id],
        }}),
    )
    .await;
    assert_media_type(
        "a handler success: a scheduled-report create",
        &created,
        200,
        FRONT_DOOR_MEDIA_TYPE,
    );
    let report: Value =
        serde_json::from_slice(created.body()).expect("the create answers a JSON document");
    let report_arn = report["arn"]
        .as_str()
        .expect("the create mints a scheduled-report arn")
        .to_string();

    let cases = [
        Case {
            label: "a handler success: a scheduled-report read",
            operation: "GetScheduledReport",
            body: json!({"arn": report_arn}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: a scheduled-report update",
            operation: "UpdateScheduledReport",
            body: json!({"arn": report_arn, "name": "Media Type Report-2"}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: a dry-run execution",
            operation: "ExecuteScheduledReport",
            body: json!({"arn": report_arn, "dryRun": true}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "a handler success: a page of the scheduled-report listing",
            operation: "ListScheduledReports",
            // `maxResults` is `@range` min 1 max 100, source:
            // `smithy_query(query="operation",operation="ListScheduledReports")`.
            body: json!({"maxResults": 1}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: a read of a scheduled report nothing is \
                    stored under",
            operation: "GetScheduledReport",
            body: json!({"arn": unknown_report}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: a delete of a scheduled report nothing is \
                    stored under",
            operation: "DeleteScheduledReport",
            body: json!({"arn": unknown_report}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: an execution of a scheduled report nothing \
                    is stored under",
            operation: "ExecuteScheduledReport",
            body: json!({"arn": unknown_report}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: an update of a dashboard nothing is stored \
                    under",
            operation: "UpdateDashboard",
            body: json!({"arn": unknown_dashboard, "name": "Renamed Dashboard"}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "an error about stored state: a policy read of a dashboard nothing is \
                    stored under",
            operation: "GetResourcePolicy",
            body: json!({"resourceArn": unknown_dashboard}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        // Last: it removes the report the rows above address.
        Case {
            label: "a handler success: a scheduled-report delete",
            operation: "DeleteScheduledReport",
            body: json!({"arn": report_arn}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
    ];

    for case in &cases {
        let response = send(&router, case.operation, &case.body).await;
        assert_media_type(case.label, &response, case.status, case.media_type);
    }
}

/// RULE: a response that REPORTS DASHBOARDS is announced by the tier that owns the dashboards
/// it reports — the curated AWS-managed catalog under the media type the model's protocol trait
/// implies, the caller's own dashboard store under the front door's own label — so which
/// announcer answered one of them is read off what the RESPONSE reports, not off the operation
/// the request named and not off the status it carries.
///
/// The rows cross the dashboard READ over every curated catalog entry an account holds without
/// creating anything (`super::dashboard_lifecycle::managed_dashboard_arns`) and over a
/// dashboard this account created, with the error that read raises about stored state — which
/// reports no dashboard at all and is the door's — and with a listing page that reports the
/// created dashboard beside the catalog.
#[tokio::test]
async fn a_dashboard_report_announces_the_tier_that_owns_what_it_reports() {
    let router = router();
    let first = ok_call(
        &router,
        "CreateDashboard",
        &json!({"name": "Read Media Type One", "widgets": []}),
    )
    .await;
    let arn = first["arn"].as_str().expect("an arn").to_string();
    ok_call(
        &router,
        "CreateDashboard",
        &json!({"name": "Read Media Type Two", "widgets": []}),
    )
    .await;
    // A well-formed `DashboardArn` for a dashboard nothing is stored under: the created one
    // with its resource id replaced, so the account id stays the engine's.
    let (prefix, _) = arn.rsplit_once('/').expect("an arn naming a resource");
    let unknown_arn = format!("{prefix}/no-such-dashboard");

    // Every curated entry, read back one by one: each is the catalog tier's own report.
    for curated in managed_dashboard_arns() {
        let response = send(&router, "GetDashboard", &json!({"arn": curated})).await;
        assert_media_type(
            &format!("the read of the curated dashboard {curated}"),
            &response,
            200,
            PROTOCOL_MEDIA_TYPE,
        );
    }

    let cases = [
        Case {
            label: "the single read of a dashboard the account created",
            operation: "GetDashboard",
            body: json!({"arn": arn.clone()}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "the listing, on a page reporting the created dashboards too",
            operation: "ListDashboards",
            // Every stored dashboard on one page: the `@range` ceiling `maxResults` declares
            // (min 1 max 100, source: `smithy_query(query="operation",
            // operation="ListDashboards")`).
            body: json!({"maxResults": 100}),
            status: 200,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
        Case {
            label: "the single read, on the error it raises about stored state",
            operation: "GetDashboard",
            body: json!({"arn": unknown_arn}),
            status: 400,
            media_type: FRONT_DOOR_MEDIA_TYPE,
        },
    ];

    for case in &cases {
        let response = send(&router, case.operation, &case.body).await;
        assert_media_type(case.label, &response, case.status, case.media_type);
    }
}

/// RULE, as an INVARIANT over the listing: EVERY page the dashboard listing serves announces
/// the tier that owns the references THAT page reports — the protocol-implied value for a page
/// holding curated references alone, the front door's own for a page holding one of the
/// caller's.
///
/// The table above states the rule row by row; this one walks the listing to its last page at
/// three page sizes — one reference per page, two per page, and the `@range` ceiling
/// `maxResults` declares (min 1 max 100, source: `smithy_query(query="operation",
/// operation="ListDashboards")`) — so a value that held only on a first page, or only on one
/// page size, fails here. The expectation of each page is computed from the `type` the page
/// itself reports for its references, and the closing assertions check the walk reached a page
/// of each kind, so a rule that collapsed onto one value would not pass unnoticed.
#[tokio::test]
async fn every_page_of_the_listing_announces_the_tier_of_what_that_page_reports() {
    let router = router();
    // One dashboard of the account's own, so the stored set holds both kinds at once.
    let created = ok_call(
        &router,
        "CreateDashboard",
        &json!({"name": "Catalog Media Type", "widgets": []}),
    )
    .await;
    let custom_arn = created["arn"].as_str().expect("an arn").to_string();

    // Walk the listing to its last page at each page size, asserting what EVERY page
    // announces — the first one and every continuation page the cursor reaches — and
    // collecting what those pages reported.
    let mut reported: BTreeSet<String> = BTreeSet::new();
    let mut curated_pages = 0_u32;
    let mut own_pages = 0_u32;
    for page_size in [1_u64, 2, 100] {
        let mut token: Option<String> = None;
        let mut pages = 0_u32;
        loop {
            let mut body = json!({ "maxResults": page_size });
            if let Some(token) = &token {
                body["nextToken"] = json!(token);
            }
            let case = format!("the listing: page {pages} of a walk {page_size} reference(s) wide");
            let response = send(&router, "ListDashboards", &body).await;
            let page: Value = serde_json::from_slice(response.body())
                .expect("a page of the listing is a JSON document");
            let references = page["dashboards"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no dashboards in {page}"))
                .clone();
            // Which tier this page is the report of: the curated catalog's exactly while every
            // reference on it is curated.
            let curated = !references.is_empty()
                && references
                    .iter()
                    .all(|reference| reference["type"].as_str() == Some(AWS_MANAGED));
            match curated {
                true => curated_pages += 1,
                false => own_pages += 1,
            }
            let expected = match curated {
                true => PROTOCOL_MEDIA_TYPE,
                false => FRONT_DOOR_MEDIA_TYPE,
            };
            assert_media_type(&case, &response, 200, expected);
            for reference in &references {
                reported.insert(
                    reference["arn"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: a reference without an arn"))
                        .to_string(),
                );
            }
            pages += 1;
            assert!(
                pages < 64,
                "case {case:?}: the walk did not reach a last page after {pages} pages"
            );
            match page["nextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert!(
            pages > 1 || page_size == 100,
            "case page size {page_size}: the walk was one page, so no continuation page was \
             exercised ({} reference(s) reported)",
            reported.len()
        );
    }
    assert!(
        reported.contains(&custom_arn),
        "case \"the walked listing\": expected it to report the dashboard this account \
         created, got {reported:?}"
    );
    assert!(
        reported.len() > 1,
        "case \"the walked listing\": expected the AWS-managed catalog beside the created \
         dashboard, got {reported:?}"
    );
    assert!(
        curated_pages > 0 && own_pages > 0,
        "case \"the walked listing\": expected the walk to serve both a page of curated \
         references alone and a page holding the account's own, got {curated_pages} curated \
         page(s) and {own_pages} other page(s)"
    );
}

/// A request that reaches this service but names no modelled operation is answered in front
/// of it — no operation of this service ran — so it keeps the media type the model's protocol
/// trait implies. The framework's own rendering for the awsJson family is kept: an unknown
/// operation is a 501 `NotImplemented`, an unreadable routing key a 400
/// `SerializationException`.
#[tokio::test]
async fn a_response_rendered_before_routing_announces_the_protocols_media_type() {
    let router = router();

    // An `X-Amz-Target` naming an operation this model does not declare.
    for operation in ["NoSuchOperation", "getdashboard", "GetDashboardExtra"] {
        let response = send(&router, operation, &json!({})).await;
        assert_media_type(operation, &response, 501, PROTOCOL_MEDIA_TYPE);
    }

    // No `X-Amz-Target` at all: the route key still resolves from the credential scope, so
    // the request reaches this service and is refused for the unreadable routing key.
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("authorization", AUTHORIZATION)
        .header("host", "bcm-dashboards.us-east-1.amazonaws.com")
        .header("content-type", PROTOCOL_MEDIA_TYPE)
        .body(Bytes::from_static(b"{}"))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_media_type("no x-amz-target", &response, 400, PROTOCOL_MEDIA_TYPE);
}

/// A transport-level failure the router detects before the request is routed at all — a
/// body that declares `aws-chunked` framing and is not framed — reaches no operation of this
/// service either, and keeps the protocol-implied media type.
#[tokio::test]
async fn a_transport_failure_announces_the_protocols_media_type() {
    let router = router();
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("authorization", AUTHORIZATION)
        .header("host", "bcm-dashboards.us-east-1.amazonaws.com")
        .header("content-type", PROTOCOL_MEDIA_TYPE)
        .header("content-encoding", "aws-chunked")
        .header("x-amz-target", "AWSBCMDashboardsService.ListDashboards")
        // Declares the framing and carries none of it.
        .body(Bytes::from_static(b"{}"))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    assert_media_type(
        "an aws-chunked body that is not framed",
        &response,
        400,
        PROTOCOL_MEDIA_TYPE,
    );
}

/// The authentication refusal, which the router renders through
/// `definition().refusal_response(..)` before this service is asked anything
/// (`vendor/smithy-server-runtime/src/multi_service_router.rs`): no seam of this service is
/// asked about it, so it keeps the media type the model's protocol trait implies.
#[tokio::test]
async fn the_authentication_refusal_announces_the_protocols_media_type() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut authenticating = MultiServiceRouter::new();
    authenticating.set_request_authentication(true);
    authenticating.register_service(EmulatedService::new(engine));

    // The signature in [`AUTHORIZATION`] is not one this emulator vended, so the request is
    // refused before the operation it names runs.
    let response = send(&authenticating, "GetDashboard", &json!({})).await;
    assert_media_type(
        "the authentication refusal",
        &response,
        403,
        PROTOCOL_MEDIA_TYPE,
    );
}
