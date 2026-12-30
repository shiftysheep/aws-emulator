// SPDX-License-Identifier: CC0-1.0

//! What the `execute-api` data plane sends after the DOCUMENT of a refusal it rendered from a
//! gateway response type's OWN default template, beside an api that customizes OTHER types.
//!
//! THE RULE UNDER TEST, one level above any one api or any one request:
//!
//! > The default body of the `MISSING_AUTHENTICATION_TOKEN` gateway response — the class a
//! > request the endpoint can place no credential or no route for is answered through — is the
//! > document that type's own default template renders followed by whatever the REFUSAL's own
//! > class sends past it: a single line terminator where the method's authorization needed a
//! > CREDENTIAL the request did not carry, and nothing at all where the endpoint could place no
//! > ROUTE for the request. Neither depends on what the api declares for OTHER response types;
//! > every
//! > other response type's default body, and every body a `responseTemplates` entry the api
//! > declared rendered, ends at its own document with no byte after it. The `Content-Length`
//! > the answer announces is the body's own byte count either way.
//!
//! Why it matters: a client that compares a refusal body byte for byte, hashes it, or
//! length-delimits it reads a payload the service never sent for every byte of difference —
//! and because what a class sends past its document is the class's own, a client cannot be
//! asked to normalise one request's ending onto another's.
//!
//! The sibling suites span the refusal CLASSES of one stage
//! ([`crate::served_refusal_body_terminator_by_class`]), what an api declares for the refused
//! type itself ([`crate::default_gateway_response_body_terminator`]) and the HOST the request
//! arrived on ([`crate::custom_domain_refusal_body_terminator`],
//! [`crate::served_refusal_on_a_socket`]). The rows here span the two dimensions none of them
//! does: WHAT about the request earned that one class (an `AWS_IAM` method reached with no
//! credential at all — the request of the recorded instance — a route the deployment holds no
//! method for, and a verb the matched resource declares no method for) crossed with whether
//! the api customizes OTHER response types at all, with the customized class and the served
//! method of the same deployment as the contrast.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the
//! gateway-response SURFACE is modelled (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists the types and
//! `PutGatewayResponse$statusCode` the status a developer may choose) and none of the bodies
//! is.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, mock_resource,
    put_integration, put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};

/// The stage both apis of this suite are deployed to.
const STAGE: &str = "guarded";

/// The response type under test, and the exception class it reports.
const REFUSED_TYPE: &str = "MISSING_AUTHENTICATION_TOKEN";
const REFUSED_CLASS: &str = "MissingAuthenticationTokenException";

/// The document that type's own default template renders.
const REFUSED_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";

/// What the endpoint sends PAST that document, per REFUSAL of that one type: a single line
/// terminator for a refusal about the request's CREDENTIAL, and nothing for one about the
/// ROUTE it addressed.
const CREDENTIAL_TERMINATOR: &str = "\n";
const ROUTE_TERMINATOR: &str = "";

/// The OTHER response type the customizing api declares a body and a status of its own for:
/// the class a method that requires an api key refuses a request presenting none through.
const CUSTOMIZED_TYPE: &str = "INVALID_API_KEY";
const CUSTOMIZED_STATUS: u16 = 451;
const CUSTOMIZED_DOCUMENT: &str = "{\"refusal\":\"no key\"}";

/// What that same class answers where the api declares nothing for it: the type's own default
/// body, which ends at its document, as the Developer Guide's gateway response table lists it.
const KEYLESS_STATUS: u16 = 403;
const KEYLESS_DOCUMENT: &str = "{\"message\":\"Forbidden\"}";

/// The routes both apis stand up: the `AWS_IAM` method, the key-required one and the open one.
const SIGNED_ROUTE: &str = "signed";
const KEYED_ROUTE: &str = "keyed";
const OPEN_ROUTE: &str = "open";

/// The body the served `MOCK` methods answer from their own response template, which reaches
/// the caller exactly as the template wrote it.
const SERVED_DOCUMENT: &str = "{\"served\":\"open\"}";

/// What a row expects of the answer.
enum Answer {
    /// The class under test, carrying the ending the refusal's own class states past the
    /// document that type's default template renders.
    TheDefault(&'static str),
    /// A refusal of another class, whose status and document depend on whether the api
    /// customized that class, and which ends at its document either way.
    AnotherClass,
    /// The answer of the method that IS served, which is the integration's own.
    Served,
}

/// One request this suite sends to a deployed stage.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The path within the stage.
    path: &'static str,
    answer: Answer,
}

const ROWS: &[Row] = &[
    Row {
        case: "the AWS_IAM method reached with no credential at all",
        verb: "GET",
        path: SIGNED_ROUTE,
        answer: Answer::TheDefault(CREDENTIAL_TERMINATOR),
    },
    Row {
        case: "a route the deployment holds no method for",
        verb: "GET",
        path: "nowhere",
        answer: Answer::TheDefault(ROUTE_TERMINATOR),
    },
    Row {
        case: "a verb the matched resource declares no method for",
        verb: "DELETE",
        path: OPEN_ROUTE,
        answer: Answer::TheDefault(ROUTE_TERMINATOR),
    },
    Row {
        case: "a key-required method reached with no key",
        verb: "GET",
        path: KEYED_ROUTE,
        answer: Answer::AnotherClass,
    },
    Row {
        case: "the open method of the same deployment",
        verb: "GET",
        path: OPEN_ROUTE,
        answer: Answer::Served,
    },
];

/// RULE: the response type under test carries its own rendered document and the ending its
/// refusal's own class states past it, whatever the api declares for other types, while every
/// other body — a default one of another class and a template the api wrote itself — ends at
/// its own document.
#[tokio::test]
async fn the_default_missing_token_body_carries_the_ending_its_refusal_states() {
    let gateway = Gateway::new();
    // The two apis the rows are crossed with: one that declares nothing at all, and one that
    // declares a body and a status of its own for ANOTHER response type — the shape of the
    // recorded instance, which customizes its signature-refusal classes and leaves the class
    // under test alone.
    for customizes_another_type in [false, true] {
        let api = deployed_api(&gateway, customizes_another_type).await;
        let declares = match customizes_another_type {
            true => "an api customizing another response type",
            false => "an api declaring nothing",
        };
        for row in ROWS {
            let case = format!("{} under {declares}", row.case);
            let (status, body) = match row.answer {
                Answer::TheDefault(terminator) => {
                    (403, format!("{REFUSED_DOCUMENT}{terminator}"))
                }
                Answer::AnotherClass => match customizes_another_type {
                    true => (CUSTOMIZED_STATUS, CUSTOMIZED_DOCUMENT.to_string()),
                    false => (KEYLESS_STATUS, KEYLESS_DOCUMENT.to_string()),
                },
                Answer::Served => (200, SERVED_DOCUMENT.to_string()),
            };
            let answered = invoke(
                &gateway,
                &api,
                row.verb,
                &format!("/{STAGE}/{}", row.path),
                &[],
            )
            .await;
            assert_eq!(
                answered.status, status,
                "case {case:?}: expected HTTP {status}, got {} with {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.body.as_bytes(),
                body.as_bytes(),
                "case {case:?}: expected the body {body:?} byte for byte, got {:?}",
                answered.body
            );
            assert_eq!(
                answered.header("content-length"),
                Some(body.len().to_string().as_str()),
                "case {case:?}: expected the announced length {}, got {:?}",
                body.len(),
                answered.header("content-length")
            );
            if let Answer::TheDefault(terminator) = row.answer {
                // Exactly what that refusal's class states past the document, and no other
                // whitespace: a space or a carriage return would be a byte this endpoint
                // never sends.
                assert_eq!(
                    &answered.body[answered.body.trim_end().len()..],
                    terminator,
                    "case {case:?}: expected the document and {terminator:?} after it, got {:?}",
                    answered.body
                );
                assert_eq!(
                    answered.header("x-amzn-errortype"),
                    Some(REFUSED_CLASS),
                    "case {case:?}: expected the class {REFUSED_CLASS:?}, got {:?}",
                    answered.header("x-amzn-errortype")
                );
            } else {
                assert_eq!(
                    &answered.body[answered.body.trim_end().len()..],
                    "",
                    "case {case:?}: expected the body to end at its document, got {:?}",
                    answered.body
                );
            }
        }
    }
}

/// An api carrying the three routes the rows address, with the OTHER response type customized
/// where `customizes_another_type` says so — stored BEFORE the api is deployed, so the stage
/// serves that declaration — and nothing declared for the type under test.
async fn deployed_api(gateway: &Gateway, customizes_another_type: bool) -> String {
    let name = match customizes_another_type {
        true => "default-body-terminator-customizing",
        false => "default-body-terminator-plain",
    };
    let (api, root) = create_api(gateway, name).await;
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
    guarded_route(
        gateway,
        &api,
        &root,
        SIGNED_ROUTE,
        json!({ "authorizationType": "AWS_IAM" }),
    )
    .await;
    guarded_route(
        gateway,
        &api,
        &root,
        KEYED_ROUTE,
        json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
    )
    .await;
    if customizes_another_type {
        let answer = gateway
            .call(
                "PUT",
                &format!("/restapis/{api}/gatewayresponses/{CUSTOMIZED_TYPE}"),
                Some(json!({
                    "statusCode": CUSTOMIZED_STATUS.to_string(),
                    "responseTemplates": { "application/json": CUSTOMIZED_DOCUMENT },
                })),
            )
            .await;
        assert_eq!(
            answer.status, 201,
            "case PutGatewayResponse({CUSTOMIZED_TYPE}): expected 201, got {} with {:?}",
            answer.status, answer.body
        );
    }
    // Nothing is declared for the type under test, so the stage serves its own default body:
    // the control plane reports it as the api's DEFAULT response for that type.
    let read = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/gatewayresponses/{REFUSED_TYPE}"),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case GetGatewayResponse({REFUSED_TYPE}): expected 200, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body.get("defaultResponse").and_then(Value::as_bool),
        Some(true),
        "case GetGatewayResponse({REFUSED_TYPE}): expected the type to be the api's default \
         response, got {:?}",
        read.body
    );
    deploy(gateway, &api, STAGE).await;
    api
}

/// A `GET` under `root` whose method carries `request` — the authorization or the key
/// requirement the row's refusal comes from — behind a `MOCK` integration that WOULD answer
/// [`SERVED_DOCUMENT`] if the gate let the call through, so a refused row is refused by the
/// gate rather than by a method that answers nothing.
async fn guarded_route(gateway: &Gateway, api: &str, root: &str, route: &str, request: Value) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(gateway, api, &resource, "GET", request).await;
    put_integration(gateway, api, &resource, "GET", json!({ "type": "MOCK" })).await;
    method_response(gateway, api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_DOCUMENT) }),
    )
    .await;
}
