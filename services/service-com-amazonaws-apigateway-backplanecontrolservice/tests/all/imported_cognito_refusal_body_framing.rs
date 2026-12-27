// SPDX-License-Identifier: CC0-1.0

//! The EXACT BYTES a deployed stage answers a request a `COGNITO_USER_POOLS` authorizer admits
//! nobody for with.
//!
//! THE RULE UNDER TEST, one level above the single recorded refusal:
//!
//! > The body the `execute-api` data plane serves for a refusal it renders from the
//! > `UNAUTHORIZED` gateway response's own default template is exactly the document that
//! > rendering produced — the compact object `{"message":"Unauthorized"}`, a fixed sentence with
//! > no variable part — and the endpoint appends no byte of its own to it, in particular no line
//! > terminator; the `Content-Length` the answer announces is that document's own byte count.
//! > The rendering belongs to the RESPONSE TYPE rather than to the gate that reached it, so the
//! > same bytes answer the refusal however the authorizer reached the api (created through
//! > `CreateAuthorizer`, or carried over from an imported definition's security scheme, under
//! > either definition version), whichever request header its `identitySource` names, and
//! > whatever the request presented there.
//!
//! `Method$authorizationType` gives `COGNITO_USER_POOLS` "for using a Cognito user pool",
//! `Authorizer$providerARNs` is "a list of the Amazon Cognito user pool ARNs for the
//! `COGNITO_USER_POOLS` authorizer" and `Authorizer$identitySource` "specifies the request header
//! mapping expression for the custom header holding the authorization token"
//! (`smithy_query(query="shape", shape="com.amazonaws.apigateway#Authorizer")`). The BODY itself
//! is recorded behaviour of the data plane, which no Smithy model covers: the gateway-response
//! surface is modelled (`smithy_query(query="operation", operation="PutGatewayResponse")` takes a
//! `responseType` of `com.amazonaws.apigateway#GatewayResponseType`, whose values include
//! `UNAUTHORIZED`, and a `statusCode`) while none of the bodies is.
//!
//! Why it matters: a client that compares a refusal body byte for byte, hashes it, trusts the
//! length the answer announced, or feeds it to a reader that rejects trailing content cannot take
//! back a byte the service never sent — and this is the refusal an unauthenticated caller of a
//! pool-gated route meets on every attempt.
//!
//! The rows span what the rule generalises over: HOW the authorizer reached the api (a Swagger
//! 2.0 `securityDefinitions` scheme, an OpenAPI 3 `components.securitySchemes` scheme, an
//! `oauth2` scheme whose extension states the identity source itself, and `CreateAuthorizer`),
//! WHICH header the identity source names (`Authorization`, a custom one), and WHAT the request
//! presented there (no such header at all, the header carrying the empty string, a value that is
//! no token) — beside the control every table of refusals needs: the identity token the pool
//! itself minted, which the same gate ADMITS, so the rows are not a stage that refuses
//! everything.
//!
//! The sibling [`crate::stage_cognito_token_refusal_class`] suite owns WHICH refusal each
//! presented value earns and is the harness reused here — the pool, the sign-in and the
//! control-plane gate — rather than a second way of standing the same thing up;
//! [`crate::stage_cognito_refusal_is_the_deployed_unauthorized_response`] owns where the
//! rendering comes from, and
//! [`crate::served_refusal_body_terminator_by_class`] frames the same `401` for a `CUSTOM`-gated
//! method, as one row of the refusal CLASSES of a single stage. What these rows add to all three
//! is the dimension none of them spans: the gate's own WIRING — the imported security scheme the
//! recorded case was provisioned by, under both definition versions — beside the identity source
//! it then reads and the value presented there, each asserted byte for byte with its announced
//! length.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, dispatch, emulator, gated_resource, parts_of, pool_with_signed_in_user, Answer,
    REGION, TOKEN_HEADER,
};

/// The stage every api of this suite is deployed to.
const STAGE: &str = "live";

/// The media type the imported integrations declare their templates under.
const JSON: &str = "application/json";

/// The status API Gateway answers the `UNAUTHORIZED` gateway response under, the exception class
/// it names and the header that class is reported in.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The WHOLE body of that refusal: the response type's own default template
/// (`{"message":$context.error.messageString}`) rendered with the refusal's own sentence, which
/// is fixed text with no variable part. Written out here rather than taken from the crate's
/// constants, and stated with no terminator of any kind, so a byte appended past the document
/// fails every row.
const UNAUTHORIZED_DOCUMENT: &str = "{\"message\":\"Unauthorized\"}";

/// A value that is no token at all, as a client holding none sends one.
const NOT_A_TOKEN: &str = "not-a-real-jwt.at.all";

/// The scheme name every imported document declares its pool scheme under, which is also the name
/// of the authorizer the import creates.
const SCHEME_NAME: &str = "pool";

/// The document the `MOCK` integration behind every gated route answers an ADMITTED call with:
/// the `sub` the authorizer published, so an admitted row is observed through the claims the gate
/// passed on rather than through a status alone.
const CLAIMS_TEMPLATE: &str = "{\"sub\":\"$context.authorizer.claims.sub\"}";

/// How the `COGNITO_USER_POOLS` authorizer of one gate reached the api.
#[derive(Debug, Clone, Copy)]
enum Wiring {
    /// Carried over from a definition's own security scheme by an import: Swagger 2.0
    /// (`securityDefinitions`) when `swagger`, OpenAPI 3 (`components.securitySchemes`)
    /// otherwise, with the scheme's own `type`, the header the SCHEME names, and the identity
    /// source its `x-amazon-apigateway-authorizer` extension states itself, if any.
    Imported {
        swagger: bool,
        scheme_type: &'static str,
        scheme_header: Option<&'static str>,
        identity_source: Option<&'static str>,
    },
    /// Created through the control plane's own `CreateAuthorizer`.
    Created,
}

/// One gate: an api standing one pool-gated `MOCK` route up, and the request header its
/// authorizer's identity source names.
struct Gate {
    case: &'static str,
    wiring: Wiring,
    /// The request header the presented value is carried in.
    header: &'static str,
    /// The path part the gated method sits on, under the api's root.
    route: &'static str,
}

const GATES: &[Gate] = &[
    Gate {
        // The shape of the recorded instance: a Swagger `securityDefinitions` scheme naming the
        // `Authorization` header, securing one route.
        case: "a swagger securityDefinitions scheme naming the Authorization header",
        wiring: Wiring::Imported {
            swagger: true,
            scheme_type: "apiKey",
            scheme_header: Some(TOKEN_HEADER),
            identity_source: None,
        },
        header: TOKEN_HEADER,
        route: "me",
    },
    Gate {
        case: "an openapi securitySchemes scheme naming a custom header",
        wiring: Wiring::Imported {
            swagger: false,
            scheme_type: "apiKey",
            scheme_header: Some("X-Pool-Token"),
            identity_source: None,
        },
        header: "X-Pool-Token",
        route: "orders",
    },
    Gate {
        case: "an oauth2 scheme whose extension states the identity source itself",
        wiring: Wiring::Imported {
            swagger: false,
            scheme_type: "oauth2",
            scheme_header: None,
            identity_source: Some("method.request.header.Auth"),
        },
        header: "Auth",
        route: "things",
    },
    Gate {
        case: "an authorizer created through the control plane",
        wiring: Wiring::Created,
        header: TOKEN_HEADER,
        route: "secure",
    },
];

/// What one request presents at the gate's identity source.
#[derive(Debug, Clone, Copy)]
enum Presented {
    /// No such header at all, as a client that holds no credential sends none.
    Nothing,
    /// The header, carrying the empty string.
    Empty,
    /// A value that is no signed token.
    NotAToken,
    /// The identity token the pool itself minted for a signed-in user, which the gate ADMITS.
    MintedToken,
}

/// One request to a deployed gate.
struct Presentation {
    case: &'static str,
    presented: Presented,
}

const PRESENTATIONS: &[Presentation] = &[
    Presentation {
        case: "no header at the identity source at all",
        presented: Presented::Nothing,
    },
    Presentation {
        case: "the identity source carrying the empty string",
        presented: Presented::Empty,
    },
    Presentation {
        case: "a value that is no token",
        presented: Presented::NotAToken,
    },
    Presentation {
        case: "the identity token the pool minted",
        presented: Presented::MintedToken,
    },
];

/// RULE: every request a pool gate admits nobody for is answered the `UNAUTHORIZED` response
/// type's own rendered document and no byte more, announcing exactly those bytes — whatever way
/// the authorizer reached the api, whichever header it reads and whatever was presented there —
/// while the token the pool minted still reaches the integration.
#[tokio::test]
async fn a_pool_gate_refusal_ends_at_its_document_and_announces_its_length() {
    let (router, _engine) = emulator();

    // The pool whose tokens every gate below trusts, and one signed-in user of it.
    let pool = pool_with_signed_in_user(&router, "refusal-framing-pool", "framing-user").await;
    let admitted = minted_subject(&pool.id_token);

    for gate in GATES {
        let api = stood_up(&router, gate, &pool.arn).await;
        for presentation in PRESENTATIONS {
            let case = format!("{}: {}", gate.case, presentation.case);
            let value = match presentation.presented {
                Presented::Nothing => None,
                Presented::Empty => Some(String::new()),
                Presented::NotAToken => Some(NOT_A_TOKEN.to_string()),
                Presented::MintedToken => Some(pool.id_token.clone()),
            };
            let mut headers: Vec<(&str, &str)> = Vec::new();
            if let Some(value) = value.as_deref() {
                headers.push((gate.header, value));
            }
            let answer = dispatch(
                &router,
                "GET",
                &format!("{api}.execute-api.{REGION}.amazonaws.com"),
                &format!("/{STAGE}/{}", gate.route),
                &headers,
                Bytes::new(),
            )
            .await;

            match presentation.presented {
                // The control: the gate that refuses the rows above ADMITS the pool's own token,
                // so what the rows pin is a refusal rather than a stage answering nothing.
                Presented::MintedToken => {
                    assert_eq!(
                        (answer.status, answer.member("sub")),
                        (200, admitted.clone()),
                        "case {case:?}: expected the integration's 200 carrying the token's sub \
                         {admitted:?}, got {}",
                        answer.summary()
                    );
                }
                _ => assert_framed(&case, &answer),
            }
        }
    }
}

/// Assert `answer` is the `UNAUTHORIZED` refusal as API Gateway frames it: its status, its
/// exception class, the rendered document byte for byte — so a line feed, a carriage return or a
/// space past it fails the row — and an announced length equal to that document's own byte count,
/// which a byte appended past the rendering would overstate.
fn assert_framed(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, UNAUTHORIZED_STATUS,
        "case {case:?}: expected HTTP {UNAUTHORIZED_STATUS}, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.text.as_bytes(),
        UNAUTHORIZED_DOCUMENT.as_bytes(),
        "case {case:?}: expected the body {UNAUTHORIZED_DOCUMENT:?} byte for byte, got {:?}",
        answer.text
    );
    assert_eq!(
        answer.header("content-length"),
        Some(UNAUTHORIZED_DOCUMENT.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?} for the body {:?}",
        UNAUTHORIZED_DOCUMENT.len(),
        answer.header("content-length"),
        answer.text
    );
    assert_eq!(
        answer.header(ERROR_TYPE_HEADER),
        Some(UNAUTHORIZED_EXCEPTION),
        "case {case:?}: expected the refusal to name {UNAUTHORIZED_EXCEPTION}, got {:?}",
        answer.headers
    );
}

/// The `sub` of the claim set the pool minted, which an admitted call carries back.
fn minted_subject(id_token: &str) -> String {
    let (_header, claims) = parts_of(id_token);
    as_str("the pool's identity token", &claims, "sub")
}

/// Stand `gate` up over the pool at `pool_arn` and release it to [`STAGE`], answering the api id.
async fn stood_up(router: &MultiServiceRouter, gate: &Gate, pool_arn: &str) -> String {
    let api = match gate.wiring {
        Wiring::Imported { .. } => {
            let imported = apigw(
                router,
                &format!("ImportRestApi({})", gate.case),
                "POST",
                "/restapis?mode=import",
                Some(definition(gate, pool_arn)),
                201,
            )
            .await;
            // An import that could carry no authorizer over leaves the route OPEN and reports a
            // warning, which would make every row below a served call rather than a refusal.
            assert_eq!(
                imported.get("warnings").and_then(Value::as_array),
                None,
                "setup {:?}: expected the import to carry the scheme over without warnings, got \
                 {imported}",
                gate.case
            );
            as_str("ImportRestApi", &imported, "id")
        }
        Wiring::Created => {
            let created = apigw(
                router,
                &format!("CreateRestApi({})", gate.case),
                "POST",
                "/restapis",
                Some(json!({ "name": format!("pool-gate-{}", gate.route) })),
                201,
            )
            .await;
            let api = as_str("CreateRestApi", &created, "id");
            let root = as_str("CreateRestApi", &created, "rootResourceId");
            gated_resource(
                router,
                &api,
                &root,
                gate.route,
                json!({
                    "name": format!("{}-gate", gate.route),
                    "type": "COGNITO_USER_POOLS",
                    "providerARNs": [pool_arn],
                    "identitySource": format!("method.request.header.{}", gate.header),
                }),
                &[],
            )
            .await;
            api
        }
    };
    apigw(
        router,
        &format!("CreateDeployment({})", gate.case),
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api
}

/// The definition document an imported gate is imported from: the pool security scheme, the one
/// operation requiring it, and the `MOCK` integration that answers an admitted call — so the
/// route is one a deployed stage serves from the api's own records.
fn definition(gate: &Gate, pool_arn: &str) -> Value {
    let Wiring::Imported {
        swagger,
        scheme_type,
        scheme_header,
        identity_source,
    } = gate.wiring
    else {
        panic!("case {:?}: only an imported gate is imported", gate.case)
    };

    let mut extension = json!({
        "type": "cognito_user_pools",
        "providerARNs": [pool_arn],
    });
    if let (Some(source), Some(members)) = (identity_source, extension.as_object_mut()) {
        members.insert("identitySource".to_string(), json!(source));
    }
    let mut scheme = json!({
        "type": scheme_type,
        "x-amazon-apigateway-authtype": "cognito_user_pools",
        "x-amazon-apigateway-authorizer": extension,
    });
    if let (Some(header), Some(members)) = (scheme_header, scheme.as_object_mut()) {
        members.insert("name".to_string(), json!(header));
        members.insert("in".to_string(), json!("header"));
    }

    let operation = json!({
        "responses": { "200": { "description": "ok" } },
        "security": [{ SCHEME_NAME: [] }],
        "x-amazon-apigateway-integration": {
            "type": "mock",
            "requestTemplates": { JSON: "{\"statusCode\": 200}" },
            "responses": {
                "default": {
                    "statusCode": "200",
                    "responseTemplates": { JSON: CLAIMS_TEMPLATE },
                },
            },
        },
    });

    let mut document = if swagger {
        json!({
            "swagger": "2.0",
            "info": { "title": gate.case, "version": "2026-12-20" },
            "securityDefinitions": { SCHEME_NAME: scheme },
        })
    } else {
        json!({
            "openapi": "3.0.1",
            "info": { "title": gate.case, "version": "2026-12-20" },
            "components": { "securitySchemes": { SCHEME_NAME: scheme } },
        })
    };
    document["paths"] = json!({ format!("/{}", gate.route): { "get": operation } });
    document
}
