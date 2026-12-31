// SPDX-License-Identifier: CC0-1.0

//! WHICH ENDPOINT a call reports it arrived at, and WHICH PATH it was asked for there —
//! asserted on the wire, for a call that arrived on a CUSTOM DOMAIN NAME of the account and
//! for one on the api's own endpoint.
//!
//! RULE 1: **`$context.path` is "the request path" — the path the CLIENT ASKED FOR at the
//! endpoint it reached.** On the api's own endpoint that is the stage and then the path within
//! the api ("for a non-proxy request URL of
//! `https://{rest-api-id}.execute-api.{region}.amazonaws.com/{stage-name}/root/child`, the
//! `$context.path` value is `/{stage-name}/root/child`"). On a custom domain name the client
//! addresses the DOMAIN and not the api — which api and stage serve the request are read out
//! of that record's own base path mappings, so no client of one ever spells a stage — and the
//! path it asked for is the base path the mapping matched and whatever follows it, with no
//! stage in it.
//!
//! RULE 2: **`$context.domainName` is "the full domain name used to invoke the API" — the
//! DOMAIN of that same endpoint**: the custom domain name for a request that arrived on one,
//! whichever published address its client dialled, and the host the client addressed
//! otherwise. Any PORT is no part of it — a port belongs to the transport rather than to the
//! name — and `$context.domainPrefix` is that host's first label.
//!
//! The rows differ along what the rules generalise over: which base path the mapping answers
//! under (`(none)` and two named ones), how deep the path under it is (the base path itself,
//! one segment, a nested resource, a parameterised one), how the client stated the host (the
//! endpoint's own host, and the reserved data-plane namespace a client of this emulator
//! carries that host in), and which endpoint it is (the custom domain name and the api's own).
//!
//! Nothing is staged in a store: the api, its stage, the domain name and every mapping are
//! created through this service's own API, and each value is read back out of a `MOCK`
//! integration's response template — the one integration type that needs no backend — so a
//! value not resolved for the call cannot pass.

use serde_json::{json, Value};

use crate::base_path_mapping::create_mapping;
use crate::domain_name_collection::created_domain;
use crate::execute_api_data_plane::{deploy, invoke_on_host, mock_resource};
use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Gateway};

/// The Region the api's own invoke host is addressed in.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to — a name no row spells at the custom domain name, which
/// is what makes a reported path carrying it a defect.
const STAGE: &str = "live";

/// The custom domain name every row but the last addresses.
const DOMAIN_NAME: &str = "reported-path.example.com";

/// The emulator's own endpoint, as a client on this machine reaches it: it names no service to
/// the front door, so such a client carries the host it cannot resolve in the path instead.
const OWN_ENDPOINT: &str = "127.0.0.1:9297";

/// The AUTHORITY of that endpoint, which is what a call addressed at it reports as its own
/// domain: the host AND the port the client dialled, because that authority is what the
/// request was made to.
const OWN_ENDPOINT_HOST: &str = OWN_ENDPOINT;

/// The reserved path segment that names a data plane of this emulator ahead of the host a
/// client could not resolve.
const EMULATOR_NAMESPACE: &str = "_aws";

/// The response template every method of the api answers with: the call's own `$context`
/// values, so what a client reads back is what the serving resolved.
const ECHOED: &str = concat!(
    r#"{"path":"$context.path","resourcePath":"$context.resourcePath","#,
    r#""stage":"$context.stage","domainName":"$context.domainName"}"#
);

/// A response-template map answering [`ECHOED`] to `application/json` callers.
fn echo_template() -> Value {
    json!({ "application/json": ECHOED })
}

/// How a row states the host it addressed.
#[derive(Clone, Copy, Debug)]
enum Addressing {
    /// The custom domain name itself, as a client that resolved it sends it.
    CustomDomain,
    /// The custom domain name carried in the reserved path namespace, as a client of this
    /// emulator — which resolves no custom domain name of the account — sends it.
    CarriedCustomDomain,
    /// The api's own `execute-api` invoke host, whose path carries the stage.
    OwnInvokeHost,
    /// The api's own endpoint carried in the reserved path namespace, as a client of this
    /// emulator — which resolves that host nowhere either — sends it.
    CarriedInvokeHost,
}

/// One row: how the request was addressed, what it asked for, and what the call has to report.
struct Row {
    case: &'static str,
    addressing: Addressing,
    /// What the client asked for at the host it addressed.
    asked_for: &'static str,
    /// The `$context.path` the call has to report.
    path: &'static str,
    /// The `$context.resourcePath` the call has to report: the template that matched.
    resource_path: &'static str,
}

/// The rows: each addressing crossed with the base paths the record's mappings answer under
/// and the shapes of the path beneath them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one segment under the (none) mapping",
            addressing: Addressing::CustomDomain,
            asked_for: "/ping",
            path: "/ping",
            resource_path: "/ping",
        },
        Row {
            case: "a nested resource under the (none) mapping",
            addressing: Addressing::CustomDomain,
            asked_for: "/shop/items",
            path: "/shop/items",
            resource_path: "/shop/items",
        },
        Row {
            case: "a parameterised resource under the (none) mapping",
            addressing: Addressing::CustomDomain,
            asked_for: "/things/7",
            path: "/things/7",
            resource_path: "/things/{id}",
        },
        Row {
            case: "a query string the path does not carry, under the (none) mapping",
            addressing: Addressing::CustomDomain,
            asked_for: "/ping?id=7&id=8",
            path: "/ping",
            resource_path: "/ping",
        },
        Row {
            case: "one segment under a named base path",
            addressing: Addressing::CustomDomain,
            asked_for: "/v1/ping",
            path: "/v1/ping",
            resource_path: "/ping",
        },
        Row {
            case: "a nested resource under a named base path",
            addressing: Addressing::CustomDomain,
            asked_for: "/v1/shop/items",
            path: "/v1/shop/items",
            resource_path: "/shop/items",
        },
        Row {
            case: "one segment under a second named base path",
            addressing: Addressing::CustomDomain,
            asked_for: "/v2-beta/ping",
            path: "/v2-beta/ping",
            resource_path: "/ping",
        },
        Row {
            case: "the named base path itself, which is the stage's root",
            addressing: Addressing::CustomDomain,
            asked_for: "/v1",
            path: "/v1",
            resource_path: "/",
        },
        Row {
            case: "one segment under the (none) mapping, with the host carried in the path",
            addressing: Addressing::CarriedCustomDomain,
            asked_for: "/ping",
            path: "/ping",
            resource_path: "/ping",
        },
        Row {
            case: "one segment under a named base path, with the host carried in the path",
            addressing: Addressing::CarriedCustomDomain,
            asked_for: "/v1/ping",
            path: "/v1/ping",
            resource_path: "/ping",
        },
        Row {
            case: "one segment on the api's own invoke host",
            addressing: Addressing::OwnInvokeHost,
            asked_for: "/ping",
            path: "/live/ping",
            resource_path: "/ping",
        },
        Row {
            case: "a parameterised resource on the api's own invoke host",
            addressing: Addressing::OwnInvokeHost,
            asked_for: "/things/7",
            path: "/live/things/7",
            resource_path: "/things/{id}",
        },
        Row {
            case: "one segment on the api's own endpoint, carried in the path",
            addressing: Addressing::CarriedInvokeHost,
            asked_for: "/ping",
            path: "/live/ping",
            resource_path: "/ping",
        },
        Row {
            case: "a nested resource on the api's own endpoint, carried in the path",
            addressing: Addressing::CarriedInvokeHost,
            asked_for: "/shop/items",
            path: "/live/shop/items",
            resource_path: "/shop/items",
        },
    ]
}

/// The api's own invoke host, `{api-id}.execute-api.{region}.amazonaws.com`.
fn invoke_host(api: &str) -> String {
    format!("{api}.execute-api.{REGION}.amazonaws.com")
}

/// The api every row reaches: a root `GET`, a one-segment resource, a nested one and a
/// parameterised one, each behind a `MOCK` integration that echoes the call's own `$context`,
/// deployed to [`STAGE`]. Answers the api id.
async fn deployed(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "reported-request-path").await;
    crate::execute_api_data_plane::mock_method(gateway, &api, &root, "GET", "200", echo_template())
        .await;
    mock_resource(gateway, &api, &root, "ping", "GET", "200", echo_template()).await;
    let shop = create_resource(gateway, &api, &root, "shop").await;
    let shop = string_member(&shop, "id", "CreateResource(shop)");
    mock_resource(gateway, &api, &shop, "items", "GET", "200", echo_template()).await;
    let things = create_resource(gateway, &api, &root, "things").await;
    let things = string_member(&things, "id", "CreateResource(things)");
    mock_resource(gateway, &api, &things, "{id}", "GET", "200", echo_template()).await;
    deploy(gateway, &api, STAGE).await;
    api
}

/// The member `name` of a reported document, as text.
fn member(case: &str, reported: &Value, name: &str) -> String {
    reported
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the call to report {name:?}, got {reported:?}")
        })
        .to_string()
}

/// RULE: a call reports the endpoint it was addressed to — the custom domain name it arrived
/// on or the api's own endpoint host — and the path the client asked for AT that endpoint:
/// base path included and stage excluded on a custom domain name, stage-qualified on the api's
/// own endpoint, however the client stated the host.
#[tokio::test]
async fn a_call_reports_the_path_it_was_asked_for_at_the_endpoint_it_reached() {
    let gateway = Gateway::new();
    let api = deployed(&gateway).await;
    created_domain(
        &gateway,
        DOMAIN_NAME,
        json!({ "endpointConfiguration": { "types": ["REGIONAL"] } }),
    )
    .await;
    // One mapping per base path a row arrives under: the catch-all spelling and two named
    // base paths.
    for base_path in ["(none)", "v1", "v2-beta"] {
        let answer = create_mapping(
            &gateway,
            DOMAIN_NAME,
            json!({ "basePath": base_path, "restApiId": api, "stage": STAGE }),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "setup CreateBasePathMapping({base_path:?}): expected 201, got {} with {:?}",
            answer.status, answer.body
        );
    }

    for row in rows() {
        let case = row.case;
        let (host, path) = match row.addressing {
            Addressing::CustomDomain => (DOMAIN_NAME.to_string(), row.asked_for.to_string()),
            Addressing::CarriedCustomDomain => (
                OWN_ENDPOINT.to_string(),
                format!("/{EMULATOR_NAMESPACE}/{DOMAIN_NAME}{}", row.asked_for),
            ),
            Addressing::OwnInvokeHost => (
                invoke_host(&api),
                format!("/{STAGE}{}", row.asked_for),
            ),
            Addressing::CarriedInvokeHost => (
                OWN_ENDPOINT.to_string(),
                format!(
                    "/{EMULATOR_NAMESPACE}/{host}/{STAGE}{asked}",
                    host = invoke_host(&api),
                    asked = row.asked_for
                ),
            ),
        };
        let answered = invoke_on_host(&gateway, &host, "GET", &path, &[]).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the stage to serve {path:?}, got {} with {:?}",
            answered.status, answered.body
        );
        let reported: Value = serde_json::from_str(&answered.body).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected the mapped response to be JSON, got {:?} ({error})",
                answered.body
            )
        });

        let got = member(case, &reported, "path");
        assert_eq!(
            got, row.path,
            "case {case:?}: expected the reported path {:?}, got {got:?}",
            row.path
        );
        let got = member(case, &reported, "resourcePath");
        assert_eq!(
            got, row.resource_path,
            "case {case:?}: expected the matched template {:?}, got {got:?}",
            row.resource_path
        );
        // The stage the record's own mapping named still serves the call, and is still
        // reported — it is the PATH that carries no stage, not the call.
        let got = member(case, &reported, "stage");
        assert_eq!(
            got, STAGE,
            "case {case:?}: expected the stage {STAGE:?}, got {got:?}"
        );
        // And the ENDPOINT the request addressed is what the call reports it arrived at: the
        // custom domain name for a request that arrived on one, whichever address its client
        // dialled, and the authority the client addressed otherwise, port and all.
        let expected = match row.addressing {
            Addressing::CustomDomain | Addressing::CarriedCustomDomain => DOMAIN_NAME.to_string(),
            Addressing::OwnInvokeHost => invoke_host(&api),
            Addressing::CarriedInvokeHost => OWN_ENDPOINT_HOST.to_string(),
        };
        let got = member(case, &reported, "domainName");
        assert_eq!(
            got, expected,
            "case {case:?}: expected the endpoint's own domain {expected:?}, got {got:?}"
        );
    }
}
