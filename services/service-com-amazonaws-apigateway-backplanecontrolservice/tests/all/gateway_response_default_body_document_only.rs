// SPDX-License-Identifier: CC0-1.0

//! What a deployed REST stage SENDS as the default body of a gateway response type, over the
//! set of types an api has moved to a status of its OWN without declaring a template.
//!
//! THE RULE UNDER TEST, one level above any one response type:
//!
//! > The default body of a gateway response type is exactly the document that type's own
//! > default template renders — `{"message":$context.error.messageString}`, so the compact JSON
//! > object carrying the class's message under `message` — and the endpoint appends no byte of
//! > its own past it, for every response type alike and whatever status the api answers that
//! > type under. The `Content-Length` the answer announces is that document's own byte count.
//!
//! Why it matters: a client that byte-compares a refusal body, hashes it, or trusts the length
//! the answer announced reads a payload the service never sent for every byte appended past the
//! document — and because every type is rendered by one serializer, a byte appended for one
//! class would make the class a client happened to hit decide whether its fixture matched.
//!
//! The rows here span the dimension the sibling suites do not: a `statusCode`-ONLY
//! customization, which leaves the type's own DEFAULT body in force under a status the developer
//! chose, applied across SEVERAL response types at once — the one case where a body appended to
//! per type would survive both a plain api (which the sibling
//! [`crate::default_gateway_response_body_terminator`] spans for one type) and a templated one
//! (whose body is the template's own rendering). Beside them stands the class a request reaching
//! no stage of the api earns, which is refused with the api's records unread so no customization
//! reaches it, and the method that IS served.
//!
//! Every expected body is COMPUTED here — serialized from the member and the class's message
//! rather than written out — so the rows state the rule and not one rendering of it.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the
//! gateway-response SURFACE is modelled (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists the types and
//! `PutGatewayResponse$statusCode` is constrained `^[1-5]\d\d$`) and none of the bodies is.

use serde_json::json;

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, mock_resource,
    put_integration, put_method, Invoked,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};

/// The stage the api of this suite is deployed to.
const STAGE: &str = "document";

/// The member every gateway response's own default template carries its message under:
/// the template is [`DEFAULT_TEMPLATE`].
const MESSAGE_MEMBER: &str = "message";

/// Every gateway response type's OWN default template, which a declaration carrying no
/// template of the developer's own leaves in force: the compact object binding the class's
/// quoted message to `message`.
const DEFAULT_TEMPLATE: &str = "{\"message\":$context.error.messageString}";

/// The sentences the three refusal classes of this suite carry.
///
/// Source: the API Gateway Developer Guide's gateway response table ("Setting up gateway
/// responses to customize error responses"), which lists each response type beside the status
/// code and the body API Gateway returns for it. The Smithy model carries the type's values
/// only (`smithy_query(query="shape", shape="com.amazonaws.apigateway#GatewayResponseType")`),
/// so the sentences are written out here rather than read from the service.
const MISSING_TOKEN_MESSAGE: &str = "Missing Authentication Token";
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The routes the rows address: the key-required method, and the one that IS served.
const KEYED_ROUTE: &str = "keyed";
const OPEN_ROUTE: &str = "open";

/// The body the served `MOCK` method answers from its own response template, which reaches the
/// caller exactly as the template wrote it.
const SERVED_DOCUMENT: &str = "{\"served\":\"open\"}";

/// The statuses the api moves each customized type to — a developer's own choice, all inside
/// `PutGatewayResponse$statusCode`'s `^[1-5]\d\d$` — so a row that keeps the type's own default
/// body is told from one that kept the type's own default status as well.
const MISSING_TOKEN_STATUS: u16 = 451;
const INVALID_API_KEY_STATUS: u16 = 402;
const ACCESS_DENIED_STATUS: u16 = 418;

/// The status a class no customization of this api reaches keeps: the one the Developer Guide's
/// table lists for `ACCESS_DENIED`.
const UNREACHED_STATUS: u16 = 403;

/// The response types this api moves to a status of its own, each with NO template, and the
/// status each is moved to.
const CUSTOMIZED: &[(&str, u16)] = &[
    ("MISSING_AUTHENTICATION_TOKEN", MISSING_TOKEN_STATUS),
    ("INVALID_API_KEY", INVALID_API_KEY_STATUS),
    ("ACCESS_DENIED", ACCESS_DENIED_STATUS),
];

/// One request this suite sends to the deployed stage, and the answer the rule owes it.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The path the client addresses, with its leading separator.
    path: &'static str,
    status: u16,
    /// The sentence the class's own default template renders the body from, or `None` for the
    /// answer a METHOD served, whose body is the integration's own.
    message: Option<&'static str>,
}

/// RULE: every default gateway-response body a stage serves is the compact document that
/// response type's own template renders and nothing past it, under the status the api moved the
/// type to, and the announced length is that document's own byte count.
#[tokio::test]
async fn every_default_gateway_response_body_is_its_own_document_alone() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway).await;

    let rows: &[Row] = &[
        Row {
            case: "a route the deployment holds no method for",
            verb: "GET",
            path: "/nowhere",
            status: MISSING_TOKEN_STATUS,
            message: Some(MISSING_TOKEN_MESSAGE),
        },
        Row {
            case: "a deeper unmatched path carrying a query string",
            verb: "GET",
            path: "/nowhere/deeper?page=2",
            status: MISSING_TOKEN_STATUS,
            message: Some(MISSING_TOKEN_MESSAGE),
        },
        Row {
            case: "a verb the matched resource declares no method for",
            verb: "DELETE",
            path: OPEN_ROUTE,
            status: MISSING_TOKEN_STATUS,
            message: Some(MISSING_TOKEN_MESSAGE),
        },
        Row {
            case: "a key-required method reached with no key",
            verb: "GET",
            path: KEYED_ROUTE,
            status: INVALID_API_KEY_STATUS,
            message: Some(FORBIDDEN_MESSAGE),
        },
        Row {
            case: "the open method of the same deployment",
            verb: "GET",
            path: OPEN_ROUTE,
            status: 200,
            message: None,
        },
    ];

    for row in rows {
        let path = match row.path.starts_with('/') {
            true => format!("/{STAGE}{}", row.path),
            false => format!("/{STAGE}/{}", row.path),
        };
        let answered = invoke(&gateway, &api, row.verb, &path, &[]).await;
        let expected = match row.message {
            Some(message) => rendered_document(message),
            None => SERVED_DOCUMENT.to_string(),
        };
        assert_framed(row.case, &answered, row.status, &expected);
    }

    // The class a request reaching NO stage of the api is refused with: taken before the api's
    // records are read, so the status-only customization of that very type does not reach it —
    // and its body is its own document alone all the same.
    let unreached = invoke(&gateway, &api, "GET", "/undeployed/open", &[]).await;
    assert_framed(
        "a stage the api does not hold",
        &unreached,
        UNREACHED_STATUS,
        &rendered_document(FORBIDDEN_MESSAGE),
    );
}

/// The document a gateway response type's own default template renders for `message`: the
/// compact JSON object carrying the sentence under [`MESSAGE_MEMBER`], serialized here rather
/// than written out, so a row states the rule and not one rendering of it.
fn rendered_document(message: &str) -> String {
    json!({ MESSAGE_MEMBER: message }).to_string()
}

/// Assert one answer: its status, the body byte for byte, that NOTHING follows the document it
/// carries, and that the length the answer announces is that body's own byte count — which a
/// byte appended past the document would overstate.
fn assert_framed(case: &str, answered: &Invoked, status: u16, expected: &str) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.body.as_bytes(),
        expected.as_bytes(),
        "case {case:?}: expected the body {expected:?} byte for byte, got {:?}",
        answered.body
    );
    assert_eq!(
        answered.body.trim_end(),
        answered.body,
        "case {case:?}: expected nothing past the document, got {:?}",
        answered.body
    );
    assert_eq!(
        answered.header("content-length"),
        Some(expected.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        expected.len(),
        answered.header("content-length")
    );
}

/// The api every row addresses: the served `MOCK` route and the key-required one, with each
/// type of [`CUSTOMIZED`] moved to a status of its own — and NO template, so the type's own
/// default body stays in force — stored before the api is deployed, so the stage serves those
/// declarations.
async fn deployed_api(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "gateway-response-document-only").await;
    mock_resource(
        gateway,
        &api,
        &root,
        OPEN_ROUTE,
        "GET",
        "200",
        json_template(SERVED_DOCUMENT),
    )
    .await;
    let resource = resource_under(gateway, &api, &root, KEYED_ROUTE).await;
    put_method(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
    )
    .await;
    put_integration(gateway, &api, &resource, "GET", json!({ "type": "MOCK" })).await;
    method_response(gateway, &api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_DOCUMENT) }),
    )
    .await;
    for (response_type, status) in CUSTOMIZED {
        let stored = gateway
            .call(
                "PUT",
                &format!("/restapis/{api}/gatewayresponses/{response_type}"),
                Some(json!({ "statusCode": status.to_string() })),
            )
            .await;
        assert_eq!(
            stored.status, 201,
            "case PutGatewayResponse({response_type}): expected 201, got {} with {:?}",
            stored.status, stored.body
        );
        // The declaration carries a status and no template of the developer's own, so what the
        // record reports for the body is the TYPE's own default template — which is what leaves
        // the type's own default body in force.
        assert_eq!(
            stored.body.get("responseTemplates"),
            Some(&json!({ "application/json": DEFAULT_TEMPLATE })),
            "case PutGatewayResponse({response_type}): expected the type's own default template, \
             got {:?}",
            stored.body
        );
    }
    deploy(gateway, &api, STAGE).await;
    api
}
