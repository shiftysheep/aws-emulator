// SPDX-License-Identifier: CC0-1.0

//! What a stage serves BENEATH a greedy `{proxy+}` resource, and what it answers for the
//! METHOD-LESS parent that resource hangs under.
//!
//! THE RULE UNDER TEST, one level above any one api:
//!
//! > A greedy `{proxy+}` resource serves every route at least one segment under its parent,
//! > whatever the depth and whatever verb is asked of its `ANY` method, binding the WHOLE
//! > remainder of the path as its own path parameter. The parent itself declares no method, so
//! > a caller allowed to invoke the route it named is told what it asked for is not there —
//! > `404` through the `RESOURCE_NOT_FOUND` gateway response, whose body is the document that
//! > response type's own default template renders and NO byte more, and whose announced length
//! > is that body's own byte count. The sentence's fixed text is `No method found matching
//! > route `, ` for http method ` and the closing full stop; the route (the path within the
//! > stage, with no leading separator) and the verb are read off the request.
//!
//! Why it matters: the refusal body is a requirement of the answer, so a client that compares
//! it byte for byte, hashes it, or trusts the `Content-Length` it announced (which the stage's
//! own access log reports as `$context.responseLength`) cannot take back a byte the endpoint
//! never sent — and nothing may terminate the rendered document. The same stage has to keep
//! SERVING every depth beneath the greedy resource, which is what tells a method-less parent
//! apart from a broken route.
//!
//! The rows span what the rule generalises over: the DEPTH the request reaches beneath the
//! greedy resource (one segment, two, three and five), the verb it uses (`GET`, `PUT`, `POST`,
//! `DELETE` — each resolved by the one `ANY` method), the segment shapes the remainder carries
//! (a bare word, a dotted file name, a name with a hyphen and digits), and — for the refusal —
//! the verb named in the sentence, which is read off the request rather than off the
//! deployment.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers:
//! `smithy_query(query="shape", shape="com.amazonaws.apigateway#GatewayResponseType")` names
//! the `RESOURCE_NOT_FOUND` class this refusal is answered through and nothing of its body.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_edge_admission::{invoke_bytes, Answered};
use crate::stage_invoke_identity_policy::{
    allow, credential, given_policy, given_session, Entity, SESSION_KEY_ID,
};

/// The stage the api is deployed to.
const STAGE: &str = "edge";

/// The media type the integration's response template is declared for.
const JSON: &str = "application/json";

/// The method-less parent the greedy resource hangs under, which is also the route the
/// not-found sentence names for a request addressed AT it.
const PARENT: &str = "library";

/// The greedy child's path part: `{proxy+}` matches the whole remainder of the path under its
/// parent.
const GREEDY: &str = "{proxy+}";

/// The resource path the greedy child is deployed under, which `$context.resourcePath` names
/// for every call it serves.
const GREEDY_PATH: &str = "/library/{proxy+}";

/// The Region the invoke host names and the api is created in, which is the Region of the
/// method ARN a grant has to name ([`invoke_bytes`] addresses that host).
const REGION: &str = "us-east-1";

/// The exception class `x-amzn-ErrorType` names for this refusal.
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// The response template the greedy method's integration answers through: the resource path
/// that resolved the call and the value the greedy parameter was bound to, so a served answer
/// says WHICH resource served it and what the remainder of the path was bound as.
const SERVED_TEMPLATE: &str =
    "{\"resourcePath\":\"$context.resourcePath\",\"proxy\":\"$input.params('proxy')\"}";

/// The sentence a route the deployment holds a resource for but serves no method of is refused
/// with; the route and the verb come from the request.
fn no_method_sentence(route: &str, verb: &str) -> String {
    format!("No method found matching route {route} for http method {verb}.")
}

/// That sentence as the response type's own default template renders it, which is the whole
/// body the endpoint sends for the refusal.
fn no_method_body(route: &str, verb: &str) -> String {
    format!("{{\"message\":\"{}\"}}", no_method_sentence(route, verb))
}

/// What a row expects of the answer.
enum Expect {
    /// The greedy method served it, with the remainder of the path bound as its parameter.
    Served {
        /// The value `proxy` is bound to, which is every segment under [`PARENT`].
        proxy: &'static str,
    },
    /// No method of the route exists, so the stage answers the not-found refusal naming the
    /// route and the verb the request carried.
    NotFound,
}

/// One request of the table: the route within the stage, the verb, and the answer the rule
/// owes it.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The path WITHIN the stage, with no leading separator — which is also the route the
    /// not-found sentence names.
    route: &'static str,
    expect: Expect,
}

const ROWS: &[Row] = &[
    Row {
        case: "one segment under the greedy resource",
        verb: "GET",
        route: "library/shelf",
        expect: Expect::Served { proxy: "shelf" },
    },
    Row {
        case: "two segments under it, another verb",
        verb: "POST",
        route: "library/shelf/row-2",
        expect: Expect::Served {
            proxy: "shelf/row-2",
        },
    },
    Row {
        case: "three segments under it, ending in a dotted file name",
        verb: "PUT",
        route: "library/shelf/row-2/book-9.txt",
        expect: Expect::Served {
            proxy: "shelf/row-2/book-9.txt",
        },
    },
    Row {
        case: "five segments under it",
        verb: "DELETE",
        route: "library/a/b/c/d/e",
        expect: Expect::Served {
            proxy: "a/b/c/d/e",
        },
    },
    Row {
        case: "the method-less parent itself",
        verb: "GET",
        route: PARENT,
        expect: Expect::NotFound,
    },
    Row {
        case: "the method-less parent asked with another verb",
        verb: "POST",
        route: PARENT,
        expect: Expect::NotFound,
    },
    Row {
        case: "the method-less parent asked with a third verb",
        verb: "DELETE",
        route: PARENT,
        expect: Expect::NotFound,
    },
];

#[tokio::test]
async fn a_greedy_proxy_serves_every_depth_and_its_methodless_parent_is_refused_not_found() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway).await;

    // The principal every row signs for, and a grant covering every method of the account's
    // apis — so the greedy method admits the call and a route the stage holds no method for is
    // answered what was looked for rather than an authorization refusal.
    given_session(&gateway);
    given_policy(
        &gateway,
        Entity::Role,
        Some(&allow(
            "execute-api:Invoke",
            &format!(
                "arn:aws:execute-api:{REGION}:{account}:*",
                account = ::engine::emulator_account_id(),
            ),
        )),
    );
    let scope = credential(SESSION_KEY_ID);

    for row in ROWS {
        let answered = invoke_bytes(
            &gateway,
            &api,
            row.verb,
            &format!("/{STAGE}/{}", row.route),
            &[("authorization", scope.as_str())],
            Bytes::new(),
        )
        .await;
        match row.expect {
            Expect::Served { proxy } => {
                assert_eq!(
                    answered.status,
                    200,
                    "case {:?}: expected the greedy method to serve {} /{}, got {} with {:?}",
                    row.case,
                    row.verb,
                    row.route,
                    answered.status,
                    answered.text()
                );
                assert_eq!(
                    member(&answered, "resourcePath").as_deref(),
                    Some(GREEDY_PATH),
                    "case {:?}: expected the call to be served by {GREEDY_PATH:?}, got {:?}",
                    row.case,
                    answered.text()
                );
                assert_eq!(
                    member(&answered, "proxy").as_deref(),
                    Some(proxy),
                    "case {:?}: expected the greedy parameter bound to {proxy:?}, got {:?}",
                    row.case,
                    answered.text()
                );
            }
            Expect::NotFound => {
                let body = no_method_body(row.route, row.verb);
                assert_eq!(
                    answered.status,
                    404,
                    "case {:?}: expected HTTP 404 for the method-less route, got {} with {:?}",
                    row.case,
                    answered.status,
                    answered.text()
                );
                assert_eq!(
                    answered.body,
                    body.as_bytes(),
                    "case {:?}: expected the body {body:?} byte for byte, got {:?}",
                    row.case,
                    answered.text()
                );
                assert_eq!(
                    answered.header("content-length"),
                    Some(body.len().to_string().as_str()),
                    "case {:?}: expected the announced length {}, got {:?}",
                    row.case,
                    body.len(),
                    answered.header("content-length")
                );
                assert_eq!(
                    answered.header("x-amzn-errortype"),
                    Some(NOT_FOUND_CLASS),
                    "case {:?}: expected the exception class {NOT_FOUND_CLASS:?}, got {:?}",
                    row.case,
                    answered.header("x-amzn-errortype")
                );
            }
        }
    }
}

/// One member of a served answer's JSON body.
fn member(answered: &Answered, name: &str) -> Option<String> {
    serde_json::from_str::<Value>(&answered.text())
        .ok()?
        .get(name)?
        .as_str()
        .map(str::to_owned)
}

/// The api under test: a method-less parent carrying one greedy child, whose `ANY` method is
/// `AWS_IAM`-authorized and answers [`SERVED_TEMPLATE`] through a `MOCK` integration — the one
/// integration type that needs no backend — deployed to [`STAGE`].
async fn deployed_api(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "greedy-proxy-depth").await;
    let parent = resource_under(gateway, &api, &root, PARENT).await;
    let greedy = resource_under(gateway, &api, &parent, GREEDY).await;
    put_method(
        gateway,
        &api,
        &greedy,
        "ANY",
        json!({ "authorizationType": "AWS_IAM" }),
    )
    .await;
    put_integration(
        gateway,
        &api,
        &greedy,
        "ANY",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, &api, &greedy, "ANY", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &greedy,
        "ANY",
        "200",
        json!({ "responseTemplates": { JSON: SERVED_TEMPLATE } }),
    )
    .await;
    deploy(gateway, &api, STAGE).await;
    api
}
