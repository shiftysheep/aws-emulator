// SPDX-License-Identifier: CC0-1.0

//! What the address an HTTP api PUBLISHED answers once the api behind it is DELETED, over a real
//! connection to that address.
//!
//! RULE: **an address this emulator published as an api's `Api$ApiEndpoint` keeps ANSWERING after
//! the api is deleted: the `execute-api` endpoint space answers an address whose api id this
//! account no longer holds itself — `404` `{"message":"Not Found"}`, at every path and for every
//! method, with no route, stage or integration of the gone api reached — rather than the address
//! ceasing to accept a connection at all.**
//!
//! `Api$ApiEndpoint` is "the URI of the API … the stage name is typically appended to this URI to
//! form a complete path to a deployed API stage": a value a caller STORES and keeps dialling, so
//! the address outlives the api's records, and what a client that kept polling it reads is the
//! endpoint's own answer. That is the same answer this service already gives for every other
//! addressing of a deleted api's endpoint (`crate::service::invoke`, the endpoint-space reading,
//! and `http_api_unresolved_endpoint_root` over the reserved data-plane path) — this suite is the
//! leg those cannot see, because the address an api publishes is a SOCKET of this service's own
//! (`crate::service::api_endpoint_socket`) and whether that socket still accepts a connection is
//! decided by nothing a request carries. A client dialling an address that refuses the connection
//! reads no status, no body and no field: it cannot tell an api that was deleted from an emulator
//! that stopped.
//!
//! The rows span what the rule generalises over: the path the request carries (the api's root, the
//! path its own route served, a deeper path under it, and a path no route ever named), the method
//! (a read, a write, and the `OPTIONS` a browser sends ahead of a cross-origin call), and whether
//! the request carries the browser-set fields of a cross-origin call at all. The recorded case is
//! ONE row: a client polling the stack's published endpoint at its root after the stack that
//! created the api was destroyed.

use serde_json::json;

use crate::http_api_backend_dispatch::control;
use crate::published_invoke_socket_front_door::{
    announced_parts, member, request, served_emulator, Answered,
};

/// The upstream the api's one route fronts, and the answer reaching that route earns: an
/// `HTTP_PROXY` integration whose `IntegrationUri` is an address only the CALLER can reach sends
/// the caller there, so a `307` naming it is proof the request resolved all the way to the route —
/// and needs no backend of this emulator to have run.
const UPSTREAM: &str = "https://upstream.example.com/items";
const SERVED: u16 = 307;

/// The status and sentence the `execute-api` endpoint space answers an address whose api id this
/// account no longer holds: fixed text, with nothing interpolated from the request.
const NOT_FOUND: u16 = 404;
const NOT_FOUND_MESSAGE: &str = "Not Found";

/// The route the api carries and the path within its stage that matches it.
const ROUTE_KEY: &str = "GET /hit";
const ROUTE_PATH: &str = "/hit";

/// The reserved stage "that serves an api's root", reached with no stage segment at all.
const DEFAULT_STAGE: &str = "$default";

/// The browser-set fields a cross-origin call carries, which decide nothing about whether an
/// address of this service answers.
const BROWSER_FIELDS: &[(&str, &str)] = &[
    ("origin", "https://app.example.com"),
    ("sec-fetch-site", "cross-site"),
];

/// The fields a CORS preflight carries beside its origin.
const PREFLIGHT_FIELDS: &[(&str, &str)] = &[
    ("origin", "https://app.example.com"),
    ("access-control-request-method", "GET"),
];

/// One request a client makes at the address the api published: the case it is, the method and
/// path it carries, and whatever browser-set fields it sends.
struct Row {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    fields: &'static [(&'static str, &'static str)],
}

/// RULE: the address an api published keeps answering the endpoint space's own `404`
/// `{"message":"Not Found"}` once the api is deleted, at every path and for every method.
#[tokio::test]
async fn a_deleted_apis_published_address_answers_the_endpoint_spaces_not_found() {
    let case = "an api deleted after its address was published";
    let (emulator, _engine) = served_emulator();

    // One api whose single route fronts an upstream the caller reaches itself, released on the
    // stage that serves the api's root.
    let (status, api) = control(
        &emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "deleted-endpoint-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi answered {status} {api}"
    );
    let api_id = member(case, &api, "apiId");
    let announced = member(case, &api, "apiEndpoint");
    let (authority, base) = announced_parts(case, &api_id, &announced);

    let (status, integration) = control(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "HTTP_PROXY",
            "integrationMethod": "GET",
            "integrationUri": UPSTREAM,
            "payloadFormatVersion": "1.0"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateIntegration answered {status} {integration}"
    );
    let integration_id = member(case, &integration, "integrationId");
    let (status, route) = control(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({
            "routeKey": ROUTE_KEY,
            "target": format!("integrations/{integration_id}")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateRoute answered {status} {route}"
    );
    let (status, stage) = control(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": DEFAULT_STAGE, "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateStage answered {status} {stage}"
    );

    // WHILE the api exists, the published address serves its route: the leg that shows the
    // address was answering for this api before it was deleted.
    let served: Answered = request(
        case,
        &authority,
        "GET",
        &format!("{base}{ROUTE_PATH}"),
        &authority,
        &[],
    )
    .await;
    assert_eq!(
        (served.status, served.field("location")),
        (SERVED, Some(UPSTREAM)),
        "case {case:?}: the published address must reach the api's route while the api exists, \
         got {served:?}"
    );

    // The api is deleted. Its records are gone, which the control plane reports.
    let (status, deleted) = control(&emulator, "DELETE", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 204,
        "case {case:?}: DeleteApi answered {status} {deleted}"
    );
    let (status, read_back) = control(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, NOT_FOUND,
        "case {case:?}: GetApi must report the api as gone, got {status} {read_back}"
    );

    // And every request at the address it published is the endpoint space's own answer — the
    // connection is accepted and answered, never refused.
    let rows: &[Row] = &[
        Row {
            case: "the api's root, as a client polling the published URI dials it",
            method: "GET",
            path: "",
            fields: &[],
        },
        Row {
            case: "the path the api's own route served",
            method: "GET",
            path: ROUTE_PATH,
            fields: &[],
        },
        Row {
            case: "a deeper path under that route",
            method: "GET",
            path: "/hit/deeper/7",
            fields: &[],
        },
        Row {
            case: "a path no route of the api ever named",
            method: "GET",
            path: "/never-a-route",
            fields: &[],
        },
        Row {
            case: "a write at the api's root",
            method: "POST",
            path: "",
            fields: &[],
        },
        Row {
            case: "a cross-origin read at the api's root",
            method: "GET",
            path: "",
            fields: BROWSER_FIELDS,
        },
        Row {
            case: "the preflight a browser sends first",
            method: "OPTIONS",
            path: "",
            fields: PREFLIGHT_FIELDS,
        },
    ];
    for row in rows {
        let Row {
            case: row_case,
            method,
            path,
            fields,
        } = row;
        let target = format!("{base}{path}");
        let target = match target.is_empty() {
            true => "/".to_string(),
            false => target,
        };
        let answered: Answered =
            request(row_case, &authority, method, &target, &authority, fields).await;
        assert_eq!(
            (answered.status, answered.message().as_str()),
            (NOT_FOUND, NOT_FOUND_MESSAGE),
            "case {row_case:?}: the address an api published must answer the endpoint space's \
             own refusal once the api is gone, got {answered:?}"
        );
        assert_eq!(
            answered.field("location"),
            None,
            "case {row_case:?}: nothing of the gone api's route may be reached, got {answered:?}"
        );
    }
}
