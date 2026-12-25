// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ROUTES a stage's `routeSettings` map names.
//!
//! The rule these cases assert: **every key of a stage write's `routeSettings` map names a
//! route of the api being staged** — the member is "Route settings for the stage, by
//! routeKey" (`smithy_query(query="operation", operation="CreateStage")`), so each entry
//! configures one route of that api — **so a write carrying a key the api holds no route for
//! is refused with the modelled `NotFoundException` (HTTP 404), the error shape named in the
//! `x-amzn-errortype` header a restJson1 client branches on, and the sentence
//! `Unable to find Route by key <routeKey> within the provided RouteSettings`, and it writes
//! nothing**: the create mints no stage, so no later reader of the api lists one, and the
//! patch leaves the stored stage document exactly as it was. Both writers of a stage's route
//! settings — `CreateStage` and `UpdateStage` — are held to it.
//!
//! The rows span what the rule generalises over: the FORM of the key (a method-and-path key,
//! a path-variable key, a greedy proxy key, the catch-all, a WebSocket selector value and the
//! lifecycle keys), WHY it names no route (no route of that path, the same path under another
//! method, the same method under another path, a key of the other protocol's grammar, a
//! selector value differing only in case, trailing whitespace), how many entries the map
//! carries (one, several, and an unknown key among known ones), and the PROTOCOL of the api
//! being staged — an HTTP api, whose route key is a request line and whose method half is
//! upper case on the wire (`crate::state::normalized_route_key`), and a WEBSOCKET api, whose
//! keys are the values its route selection expression yields and are matched as written. The
//! recorded case that filed the issue — a `CreateStage` whose `routeSettings` name one route
//! key the api has no route for, and the `GetStages` that followed it — is ONE row of the
//! first table and the last case of this suite.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{
    as_str, call, call_reading_headers, emulator, error_code, ERROR_TYPE_HEADER,
};

/// AWS's sentence for a `routeSettings` key the api being staged holds no route for: fixed
/// text with the offending route key quoted verbatim inside it. Written out here rather than
/// taken from the service, so the cases assert the rule.
fn no_such_route(route_key: &str) -> String {
    format!("Unable to find Route by key {route_key} within the provided RouteSettings")
}

/// Which api of the fixture a row is aimed at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Protocol {
    /// An HTTP api, whose route keys are request lines.
    Http,
    /// A WEBSOCKET api, whose route keys are selector values.
    WebSocket,
}

/// The routes the HTTP api of the fixture holds, so every key below either names one of them
/// or demonstrably names none.
const HTTP_ROUTES: &[&str] = &["GET /items", "POST /items", "ANY /{proxy+}", "GET /orders/{id}"];

/// The routes the WEBSOCKET api of the fixture holds: the connect lifecycle route, the
/// catch-all, and one selector value of its own.
const WEBSOCKET_ROUTES: &[&str] = &["$connect", "$default", "sendmessage"];

/// One row: a `routeSettings` map a stage write carries, and the key of it that names no
/// route of the api being staged — `None` for a map every key of which names one.
struct Row {
    case: &'static str,
    protocol: Protocol,
    settings: Value,
    unresolved: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // --- keys that name no route of the api
        Row {
            case: "a method and path the api holds no route for, the recorded case",
            protocol: Protocol::Http,
            settings: json!({
                "GET /nosuch": { "throttlingBurstLimit": 10, "throttlingRateLimit": 5.0 }
            }),
            unresolved: Some("GET /nosuch"),
        },
        Row {
            case: "the path of a route the api holds, under another method",
            protocol: Protocol::Http,
            settings: json!({ "DELETE /items": { "detailedMetricsEnabled": true } }),
            unresolved: Some("DELETE /items"),
        },
        Row {
            case: "the method of a route the api holds, under another path",
            protocol: Protocol::Http,
            settings: json!({ "GET /items/{id}": {} }),
            unresolved: Some("GET /items/{id}"),
        },
        Row {
            case: "the catch-all, on an api holding no catch-all route",
            protocol: Protocol::Http,
            settings: json!({ "$default": { "throttlingRateLimit": 2.5 } }),
            unresolved: Some("$default"),
        },
        Row {
            case: "a greedy proxy key the api holds no route for",
            protocol: Protocol::Http,
            settings: json!({ "ANY /{other+}": { "detailedMetricsEnabled": false } }),
            unresolved: Some("ANY /{other+}"),
        },
        Row {
            case: "one unknown key among keys the api does hold routes for",
            protocol: Protocol::Http,
            settings: json!({
                "GET /items": { "detailedMetricsEnabled": true },
                "GET /nosuch": { "throttlingBurstLimit": 3 },
                "POST /items": { "throttlingRateLimit": 1.5 }
            }),
            unresolved: Some("GET /nosuch"),
        },
        Row {
            case: "a key differing from a route of the api only in trailing whitespace",
            protocol: Protocol::Http,
            settings: json!({ "GET /items ": {} }),
            unresolved: Some("GET /items "),
        },
        Row {
            case: "a selector value of the other protocol's grammar, on an HTTP api",
            protocol: Protocol::Http,
            settings: json!({ "sendmessage": { "throttlingBurstLimit": 1 } }),
            unresolved: Some("sendmessage"),
        },
        Row {
            case: "a selector value differing from a socket route only in case",
            protocol: Protocol::WebSocket,
            settings: json!({ "sendMessage": { "loggingLevel": "INFO" } }),
            unresolved: Some("sendMessage"),
        },
        Row {
            case: "a lifecycle key the socket api holds no route for",
            protocol: Protocol::WebSocket,
            settings: json!({ "$disconnect": { "loggingLevel": "OFF" } }),
            unresolved: Some("$disconnect"),
        },
        // --- maps every key of which names a route of the api
        Row {
            case: "the route of the api the recorded accepted stage throttles",
            protocol: Protocol::Http,
            settings: json!({
                "GET /items": { "throttlingBurstLimit": 10, "throttlingRateLimit": 5.0 }
            }),
            unresolved: None,
        },
        Row {
            case: "every route the api holds at once",
            protocol: Protocol::Http,
            settings: json!({
                "GET /items": { "detailedMetricsEnabled": true },
                "POST /items": { "throttlingRateLimit": 2.5 },
                "ANY /{proxy+}": { "throttlingBurstLimit": 5 },
                "GET /orders/{id}": {}
            }),
            unresolved: None,
        },
        Row {
            case: "an empty map, which names no route at all",
            protocol: Protocol::Http,
            settings: json!({}),
            unresolved: None,
        },
        Row {
            case: "the lifecycle route of a socket api, with the members only it supports",
            protocol: Protocol::WebSocket,
            settings: json!({
                "$connect": { "dataTraceEnabled": true, "loggingLevel": "INFO" }
            }),
            unresolved: None,
        },
        Row {
            case: "the catch-all and a selector value of a socket api",
            protocol: Protocol::WebSocket,
            settings: json!({
                "$default": { "loggingLevel": "ERROR" },
                "sendmessage": { "throttlingBurstLimit": 2 }
            }),
            unresolved: None,
        },
    ]
}

/// Create one api of `protocol` carrying `routes`, and answer its `ApiId`.
async fn api_with_routes(
    emulator: &MultiServiceRouter,
    name: &str,
    protocol: Protocol,
    routes: &[&str],
) -> String {
    let mut request = json!({
        "name": name,
        "protocolType": match protocol {
            Protocol::Http => "HTTP",
            Protocol::WebSocket => "WEBSOCKET",
        }
    });
    if protocol == Protocol::WebSocket {
        // "This property is required for WebSocket APIs"
        // (`CreateApi$RouteSelectionExpression`).
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "fixture {name:?}: expected 201 from CreateApi, got {status} {created}"
    );
    let api_id = as_str(&created, "apiId");
    for route_key in routes {
        let (status, route) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(json!({ "routeKey": route_key })),
        )
        .await;
        assert_eq!(
            status, 201,
            "fixture {name:?}: expected 201 from CreateRoute for {route_key:?}, got {status} \
             {route}"
        );
    }
    api_id
}

/// The two apis every row is aimed at, each holding the routes of its own protocol.
struct Fixture {
    http: String,
    websocket: String,
}

impl Fixture {
    async fn build(emulator: &MultiServiceRouter, label: &str) -> Self {
        Self {
            http: api_with_routes(
                emulator,
                &format!("{label}-http"),
                Protocol::Http,
                HTTP_ROUTES,
            )
            .await,
            websocket: api_with_routes(
                emulator,
                &format!("{label}-socket"),
                Protocol::WebSocket,
                WEBSOCKET_ROUTES,
            )
            .await,
        }
    }

    /// The api a row of `protocol` is aimed at.
    fn api(&self, protocol: Protocol) -> &str {
        match protocol {
            Protocol::Http => &self.http,
            Protocol::WebSocket => &self.websocket,
        }
    }
}

/// `CreateStage` on `api_id`, keeping the response headers: a failure's error SHAPE travels
/// in a header on this wire.
async fn create_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    request: Value,
) -> (u16, http::HeaderMap, Value) {
    call_reading_headers(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(request),
    )
    .await
}

/// `UpdateStage` on one stage of `api_id`, keeping the response headers.
async fn update_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    stage_name: &str,
    patch: Value,
) -> (u16, http::HeaderMap, Value) {
    call_reading_headers(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}/stages/{stage_name}"),
        Some(patch),
    )
    .await
}

/// `GetStage`.
async fn get_stage(emulator: &MultiServiceRouter, api_id: &str, stage_name: &str) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages/{stage_name}"),
        None,
    )
    .await
}

/// Every stage `GetStages` reports for `api_id`, as the documents it listed.
async fn listed_stages(emulator: &MultiServiceRouter, api_id: &str) -> Vec<Value> {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}/stages"), None).await;
    assert_eq!(
        status, 200,
        "expected 200 from GetStages, got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("GetStages must report an items list, got {body}"))
        .clone()
}

/// Assert one refusal of a `routeSettings` key the api holds no route for: the modelled 404,
/// the error shape in the header a restJson1 client reads it from, and the sentence naming
/// exactly that key.
fn assert_unresolved_route(
    case: &str,
    route_key: &str,
    status: u16,
    headers: &http::HeaderMap,
    body: &Value,
) {
    assert_eq!(
        status, 404,
        "case {case:?}: expected 404 from the stage write, got {status} {body}"
    );
    assert_eq!(
        headers
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok()),
        Some("NotFoundException"),
        "case {case:?}: expected the error shape in {ERROR_TYPE_HEADER}, got {headers:?}"
    );
    assert_eq!(
        error_code(body),
        "NotFoundException",
        "case {case:?}: expected NotFoundException, got {body}"
    );
    let expected = no_such_route(route_key);
    assert_eq!(
        as_str(body, "message"),
        expected,
        "case {case:?}: expected the refusal {expected:?}, got {body}"
    );
}

#[tokio::test]
async fn a_create_whose_route_settings_name_an_absent_route_is_refused_and_mints_nothing() {
    let emulator = emulator();
    let fixture = Fixture::build(&emulator, "create").await;

    for (index, row) in rows().into_iter().enumerate() {
        let api_id = fixture.api(row.protocol).to_string();
        let stage_name = format!("probe{index}");
        let mut request = json!({ "stageName": stage_name });
        request["routeSettings"] = row.settings.clone();
        let (status, headers, body) = create_stage(&emulator, &api_id, request).await;

        let Some(unresolved) = row.unresolved else {
            // A map every key of which names a route of the api is accepted, and the stage
            // reports the settings it was created with.
            assert_eq!(
                status, 201,
                "case {:?}: expected 201 from CreateStage, got {status} {body}",
                row.case
            );
            assert_eq!(
                body.get("routeSettings"),
                Some(&row.settings),
                "case {:?}: expected the created stage to carry {}, got {body}",
                row.case,
                row.settings
            );
            // The write is what a later caller sees, not only what the create answered.
            let (status, fetched) = get_stage(&emulator, &api_id, &stage_name).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected 200 from GetStage, got {status} {fetched}",
                row.case
            );
            assert_eq!(
                fetched.get("routeSettings"),
                Some(&row.settings),
                "case {:?}: expected GetStage to report the stored settings, got {fetched}",
                row.case
            );
            continue;
        };

        assert_unresolved_route(row.case, unresolved, status, &headers, &body);

        // The refused create minted nothing: the name it tried to take is still free, and no
        // reader of the api lists a stage under it.
        let (status, fetched) = get_stage(&emulator, &api_id, &stage_name).await;
        assert_eq!(
            status, 404,
            "case {:?}: a refused CreateStage must mint no stage, got {status} {fetched}",
            row.case
        );
        let names: Vec<String> = listed_stages(&emulator, &api_id)
            .await
            .iter()
            .map(|stage| as_str(stage, "stageName"))
            .collect();
        assert!(
            !names.contains(&stage_name),
            "case {:?}: expected {stage_name:?} to be absent from GetStages, got {names:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_patch_whose_route_settings_name_an_absent_route_is_refused_and_rewrites_nothing() {
    let emulator = emulator();
    let fixture = Fixture::build(&emulator, "patch").await;

    // One stage per api to patch, each carrying settings for a route its api does hold, so a
    // refusal is attributable to the patch's own map and the stored one can be compared.
    for (protocol, settings) in [
        (Protocol::Http, json!({ "GET /items": { "throttlingBurstLimit": 4 } })),
        (Protocol::WebSocket, json!({ "$connect": { "loggingLevel": "INFO" } })),
    ] {
        let (status, _headers, created) = create_stage(
            &emulator,
            fixture.api(protocol),
            json!({ "stageName": "live", "routeSettings": settings }),
        )
        .await;
        assert_eq!(
            status, 201,
            "fixture {protocol:?}: expected 201 from CreateStage, got {status} {created}"
        );
    }

    for row in rows() {
        let api_id = fixture.api(row.protocol).to_string();
        let (status, stored) = get_stage(&emulator, &api_id, "live").await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetStage before the patch, got {status} {stored}",
            row.case
        );

        let patch = json!({ "routeSettings": row.settings });
        let (status, headers, body) = update_stage(&emulator, &api_id, "live", patch).await;

        let Some(unresolved) = row.unresolved else {
            // A patch replaces the stored map wholesale, so an accepted one is reported back
            // and read back exactly as it came.
            assert_eq!(
                status, 200,
                "case {:?}: expected 200 from UpdateStage, got {status} {body}",
                row.case
            );
            let (status, fetched) = get_stage(&emulator, &api_id, "live").await;
            assert_eq!(
                status, 200,
                "case {:?}: expected 200 from GetStage after the patch, got {status} {fetched}",
                row.case
            );
            assert_eq!(
                fetched.get("routeSettings"),
                Some(&row.settings),
                "case {:?}: expected the patched settings {}, got {fetched}",
                row.case,
                row.settings
            );
            continue;
        };

        assert_unresolved_route(row.case, unresolved, status, &headers, &body);

        // The refused patch rewrote nothing: the whole stage document is what it was.
        let (status, fetched) = get_stage(&emulator, &api_id, "live").await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetStage, got {status} {fetched}",
            row.case
        );
        assert_eq!(
            fetched, stored,
            "case {:?}: a refused UpdateStage must leave the stage as it was",
            row.case
        );
    }
}

#[tokio::test]
async fn get_stages_lists_only_the_stages_the_accepted_writes_created() {
    let emulator = emulator();
    let fixture = Fixture::build(&emulator, "listed").await;
    let api_id = fixture.http.clone();

    // The accepted create: route settings for a route the api holds.
    let accepted = json!({ "GET /items": { "throttlingBurstLimit": 10, "throttlingRateLimit": 5.0 } });
    let (status, _headers, created) = create_stage(
        &emulator,
        &api_id,
        json!({ "stageName": "accepted", "routeSettings": accepted }),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from the accepted CreateStage, got {status} {created}"
    );

    // The refused create that follows it, keyed on a route the api has no route for.
    let (status, headers, body) = create_stage(
        &emulator,
        &api_id,
        json!({
            "stageName": "refused",
            "routeSettings": { "GET /nosuch": { "throttlingBurstLimit": 1 } }
        }),
    )
    .await;
    assert_unresolved_route(
        "the create that follows an accepted one",
        "GET /nosuch",
        status,
        &headers,
        &body,
    );

    // So the api holds exactly the one stage the accepted create minted, carrying the entry
    // for the route that does exist — a reader taking the first item resolves to that stage.
    let listed = listed_stages(&emulator, &api_id).await;
    let names: Vec<String> = listed
        .iter()
        .map(|stage| as_str(stage, "stageName"))
        .collect();
    assert_eq!(
        names,
        vec!["accepted".to_string()],
        "expected GetStages to report only the accepted stage, got {names:?}"
    );
    assert_eq!(
        listed[0].get("routeSettings"),
        Some(&accepted),
        "expected the listed stage to carry the settings it was created with, got {}",
        listed[0]
    );
}

#[tokio::test]
async fn a_route_settings_entry_is_stored_under_the_key_its_route_carries() {
    let emulator = emulator();
    let fixture = Fixture::build(&emulator, "stored").await;

    // The key an entry is stored and reported under is the key the ROUTE it configures carries:
    // the settings of a route are read back by that key, so an entry keyed in any other form
    // would configure nothing. An HTTP api's route key carries its method half upper-cased —
    // a method is upper case on the wire — so a settings key that writes it in another case
    // names the same route and is stored under that route's key; a WEBSOCKET api's keys are
    // selector values and are stored exactly as written.
    // (case, the api, the key the request writes, the key the stage must report it under)
    let rows = [
        ("the method half as the route carries it", Protocol::Http, "GET /items", "GET /items"),
        ("the method half in lower case", Protocol::Http, "get /items", "GET /items"),
        ("the method half in mixed case", Protocol::Http, "GeT /items", "GET /items"),
        (
            "a greedy proxy key, whose path is case-sensitive",
            Protocol::Http,
            "any /{proxy+}",
            "ANY /{proxy+}",
        ),
        (
            "a selector value of a socket api",
            Protocol::WebSocket,
            "sendmessage",
            "sendmessage",
        ),
        (
            "a lifecycle key of a socket api",
            Protocol::WebSocket,
            "$connect",
            "$connect",
        ),
    ];
    for (index, (case, protocol, written, stored)) in rows.into_iter().enumerate() {
        let api_id = fixture.api(protocol).to_string();
        let stage_name = format!("stored{index}");
        let (status, _headers, created) = create_stage(
            &emulator,
            &api_id,
            json!({
                "stageName": stage_name,
                "routeSettings": { written: { "throttlingBurstLimit": 9 } }
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateStage for {written:?}, got {status} {created}"
        );
        let expected = json!({ stored: { "throttlingBurstLimit": 9 } });
        assert_eq!(
            created.get("routeSettings"),
            Some(&expected),
            "case {case:?}: expected the stage to carry {expected}, got {created}"
        );
        let (status, fetched) = get_stage(&emulator, &api_id, &stage_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetStage, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("routeSettings"),
            Some(&expected),
            "case {case:?}: expected GetStage to report {expected}, got {fetched}"
        );

        // And a patch keys the map it replaces the same way, so the two writers of a stage's
        // route settings cannot store one route's settings under two keys.
        let (status, _headers, patched) = update_stage(
            &emulator,
            &api_id,
            &stage_name,
            json!({ "routeSettings": { written: { "throttlingBurstLimit": 3 } } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateStage for {written:?}, got {status} {patched}"
        );
        let expected = json!({ stored: { "throttlingBurstLimit": 3 } });
        assert_eq!(
            patched.get("routeSettings"),
            Some(&expected),
            "case {case:?}: expected the patched stage to carry {expected}, got {patched}"
        );
    }
}
