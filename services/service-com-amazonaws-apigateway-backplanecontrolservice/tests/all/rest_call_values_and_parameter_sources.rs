// SPDX-License-Identifier: CC0-1.0

//! The VALUES OF ONE CALL a REST api's mapping templates and parameter mappings are resolved
//! against, over the whole surface this suite's rules name.
//!
//! RULES, each asserted over a table whose rows vary what it generalises over:
//!
//! 1. The `$context` map a template renders against carries, for EVERY request a stage serves,
//!    the DEPLOYMENT the stage serves the request out of (`$context.deploymentId`), whether the
//!    stage's CANARY served it (`$context.isCanaryRequest` — `true` for one the canary answered,
//!    `false` for one the stage's own deployment answered while a canary was in place, and
//!    nothing at all for a stage that carries no canary), the authority the request was made to
//!    (`$context.domainName`, "the full domain name used to invoke the API", and
//!    `$context.domainPrefix`, its first label), the account the api belongs to
//!    (`$context.accountId`) and the deployed template the call matched
//!    (`$context.resourcePath`).
//! 2. A reference naming a value THIS CALL DOES NOT CARRY renders as the empty string rather
//!    than leaving the stage unable to answer: a stage variable the stage does not define, and a
//!    plain variable nothing assigned. `#if` is then decided over that value — only the boolean
//!    `false` and an absent value are false, so a set empty string is TRUE, and the text `false`
//!    is a non-empty string, which is true as well while `#if($flag == 'false')` is also true.
//! 3. `$util.parseJson` answers the OBJECT REPRESENTATION of the document it is given: an
//!    object, an array or a string comes back as the value it parsed to, and a top-level number
//!    or boolean, which has none, comes to the empty value.
//! 4. `$util.base64Decode` decodes over both alphabets RFC 4648 states — the standard one and
//!    the URL-safe one, whose `-` and `_` stand for `+` and `/` — with padding or none and with
//!    non-alphabet noise skipped, so one value decodes to one byte string however it was
//!    spelled.
//! 5. A response parameter may be mapped from the backend body WHOLE
//!    (`integration.response.body`) or from one field of it
//!    (`integration.response.body.{JSON-expression}`); a JSON expression naming no field of what
//!    the backend answered sends its header EMPTY.
//! 6. An integration request parameter may be mapped from the client's BODY, whole or by a JSON
//!    expression over it (`method.request.body[.{JSON-expression}]`), and the named field reaches
//!    the backend as the mapped header or query-string value; a path naming no field of the body
//!    sends an empty value.
//! 7. A path parameter binds the segment of the request line AS SENT, percent-escapes and all,
//!    so an escaped `/` stays inside the one segment it was written in.
//! 8. A mapping expression this service cannot read is refused 400 `BadRequestException` in the
//!    validator's own envelope (`crate::ops::put_method::invalid_mapping_expression`), on the
//!    SOURCE side of an integration request parameter and of an integration response parameter
//!    alike.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::put_method::invalid_mapping_expression;

use crate::execute_api_data_plane::{
    integration_response, invoke as invoke_without_body, method_response, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{assert_failure, create_api, resource_under, string_member, Gateway};
use crate::stage_request_validation::{invoke, JSON, STAGE};

/// The stage variables the stage of every case carries: one name a template reads and no other,
/// so a template naming a second one names a variable the stage does not define.
fn stage_variables() -> Value {
    json!({ "tier": "gold" })
}

/// The account every api of this emulator belongs to, which `$context.accountId` names.
const ACCOUNT: &str = "000000000000";

/// The Region the invoke host is addressed in; any Region is served.
const REGION: &str = "us-east-1";

/// The authority a client of an api's own endpoint addresses, which is what the call reports as
/// its `$context.domainName`.
fn invoke_authority(api: &str) -> String {
    format!("{api}.execute-api.{REGION}.amazonaws.com")
}

/// `CreateDeployment` with no stage of its own, as its deployment id.
async fn deployment_of(gateway: &Gateway, api: &str) -> String {
    let answer = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "description": "the snapshot the stage serves" })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case CreateDeployment({api}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    string_member(&answer.body, "id", "CreateDeployment")
}

/// `CreateStage` for [`STAGE`] over `deployment`, carrying [`stage_variables`].
async fn create_stage(gateway: &Gateway, api: &str, deployment: &str) {
    let answer = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/stages"),
            Some(json!({
                "stageName": STAGE,
                "deploymentId": deployment,
                "variables": stage_variables(),
            })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case CreateStage({STAGE}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
}

/// A `POST` method on `resource` with a `MOCK` integration whose request template names the
/// status, and one integration response rendering `template`.
async fn mock_route(gateway: &Gateway, api: &str, resource: &str, template: &str) {
    put_method(
        gateway,
        api,
        resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        api,
        resource,
        "POST",
        json!({ "type": "MOCK", "requestTemplates": { JSON: r#"{"statusCode": 200}"# } }),
    )
    .await;
    method_response(gateway, api, resource, "POST", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        resource,
        "POST",
        "200",
        json!({ "responseTemplates": { JSON: template } }),
    )
    .await;
}

/// The body a case's route answered, as the JSON document it is.
fn answered_document(case: &str, status: u16, body: &str) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected the stage to serve the rendered template, got {status} with \
         {body:?}"
    );
    serde_json::from_str(body)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a JSON body, got {body:?} ({error})"))
}

/// The response template the call-values case renders: every `$context` member the rule names,
/// beside the stage variable the stage defines.
const CALL_VALUES: &str = concat!(
    r#"{"deployment":"$context.deploymentId","canary":"$context.isCanaryRequest","#,
    r#""domain":"$context.domainName","prefix":"$context.domainPrefix","#,
    r#""owner":"$context.accountId","route":"$context.resourcePath","#,
    r#""tier":"$stageVariables.tier"}"#
);

/// RULE 1: see the module docs — the deployment a request is served out of, whether the canary
/// served it, where it arrived and what it matched, for every request a stage serves.
///
/// The rows vary what the rule generalises over: whether the stage carries a canary at all, the
/// share of traffic that canary takes (none of it, all of it), and therefore which deployment
/// the request is served out of.
#[tokio::test]
async fn a_response_template_renders_the_values_of_the_call_it_serves() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "rest-call-values").await;
    let resource = resource_under(&gateway, &api, &root, "values").await;
    mock_route(&gateway, &api, &resource, CALL_VALUES).await;
    let base = deployment_of(&gateway, &api).await;
    create_stage(&gateway, &api, &base).await;

    let authority = invoke_authority(&api);
    let prefix = api.clone();
    let served = |case: &'static str, deployment: &str, canary: &str| {
        json!({
            "deployment": deployment,
            "canary": canary,
            "domain": authority.clone(),
            "prefix": prefix.clone(),
            "owner": ACCOUNT,
            "route": "/values",
            "tier": "gold",
            "case": case,
        })
    };

    // The stage as created: no canary, so no request it serves is marked either way.
    let answered = invoke(
        &gateway,
        &api,
        "POST",
        &format!("/{STAGE}/values"),
        &[("content-type", JSON)],
        "",
    )
    .await;
    let case = "a stage carrying no canary at all";
    let mut document = answered_document(case, answered.status, &answered.body);
    document["case"] = json!(case);
    assert_eq!(
        document,
        served(case, &base, ""),
        "case {case:?}: expected the base deployment and no canary marking, got {document}"
    );

    // A canary of its own deployment taking NONE of the traffic: the stage's own deployment
    // serves every request, and each is marked as the canary's not.
    let canary = {
        let answer = gateway
            .call(
                "POST",
                &format!("/restapis/{api}/deployments"),
                Some(json!({
                    "stageName": STAGE,
                    "canarySettings": { "percentTraffic": 0.0 },
                })),
            )
            .await;
        assert_eq!(
            answer.status, 201,
            "case CreateDeployment(canary): expected 201, got {} with {:?}",
            answer.status, answer.body
        );
        string_member(&answer.body, "id", "CreateDeployment(canary)")
    };
    let answered = invoke(
        &gateway,
        &api,
        "POST",
        &format!("/{STAGE}/values"),
        &[("content-type", JSON)],
        "",
    )
    .await;
    let case = "a canary taking none of the traffic";
    let mut document = answered_document(case, answered.status, &answered.body);
    document["case"] = json!(case);
    assert_eq!(
        document,
        served(case, &base, "false"),
        "case {case:?}: expected the base deployment and a request the canary did not serve, \
         got {document}"
    );

    // The same canary taking ALL of it: its own deployment serves every request, and each is
    // marked as the canary's.
    let patched = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{STAGE}"),
            Some(json!({
                "patchOperations": [
                    { "op": "replace", "path": "/canarySettings/percentTraffic", "value": "100" }
                ]
            })),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "case UpdateStage(percentTraffic=100): expected 200, got {} with {:?}",
        patched.status, patched.body
    );
    let answered = invoke(
        &gateway,
        &api,
        "POST",
        &format!("/{STAGE}/values"),
        &[("content-type", JSON)],
        "",
    )
    .await;
    let case = "a canary taking all of the traffic";
    let mut document = answered_document(case, answered.status, &answered.body);
    document["case"] = json!(case);
    assert_eq!(
        document,
        served(case, &canary, "true"),
        "case {case:?}: expected the canary's own deployment and a request it served, got \
         {document}"
    );
}

/// One rendering case: the response template under test, the headers the request carries, and
/// the body the stage must answer.
struct Rendered {
    case: &'static str,
    template: &'static str,
    headers: &'static [(&'static str, &'static str)],
    body: &'static str,
}

/// The path part of the route the row at `index` sits on.
fn route_of(index: usize) -> String {
    format!("row-{index}")
}

/// The rows rules 2, 3 and 4 are asserted over.
const RENDERED: &[Rendered] = &[
    // RULE 2: a value the call does not carry.
    Rendered {
        case: "a stage variable the stage defines beside one it does not",
        template: r#"{"tier":"$stageVariables.tier","flavour":"$stageVariables.flavour"}"#,
        headers: &[],
        body: r#"{"tier":"gold","flavour":""}"#,
    },
    Rendered {
        case: "a stage variable named through the map's own get",
        template: r#"{"tier":"$stageVariables.get('tier')","flavour":"$stageVariables.get('nope')"}"#,
        headers: &[],
        body: r#"{"tier":"gold","flavour":""}"#,
    },
    Rendered {
        case: "a plain variable nothing assigned",
        template: r#"{"who":"$nobody"}"#,
        headers: &[],
        body: r#"{"who":""}"#,
    },
    // RULE 2: the truthiness of the value a conditional is decided over.
    Rendered {
        case: "a conditional over a header the request did not send",
        template: "#set($flag = $input.params('x-flag'))\
                   {\"shown\":\"#if($flag)yes#{else}no#end\",\
                   \"isfalse\":\"#if($flag == 'false')yes#{else}no#end\"}",
        headers: &[],
        body: r#"{"shown":"yes","isfalse":"no"}"#,
    },
    Rendered {
        case: "a conditional over the text false, which is a non-empty string",
        template: "#set($flag = $input.params('x-flag'))\
                   {\"shown\":\"#if($flag)yes#{else}no#end\",\
                   \"isfalse\":\"#if($flag == 'false')yes#{else}no#end\"}",
        headers: &[("x-flag", "false")],
        body: r#"{"shown":"yes","isfalse":"yes"}"#,
    },
    Rendered {
        case: "a conditional over the boolean false itself, which is the one false value",
        template: "#set($flag = false){\"shown\":\"#if($flag)yes#{else}no#end\"}",
        headers: &[],
        body: r#"{"shown":"no"}"#,
    },
    // RULE 3: what $util.parseJson answers for each kind of top-level document.
    Rendered {
        case: "parseJson of an object, whose members are then read",
        template: "#set($p = $util.parseJson($input.params('x-doc')))\
                   {\"deep\":\"$p.a.b\"}",
        headers: &[("x-doc", r#"{"a":{"b":"found"}}"#)],
        body: r#"{"deep":"found"}"#,
    },
    Rendered {
        case: "parseJson of an array, whose elements are then read",
        template: "#set($p = $util.parseJson($input.params('x-doc')))\
                   {\"first\":$p[0],\"size\":$p.size()}",
        headers: &[("x-doc", "[7,8]")],
        body: r#"{"first":7,"size":2}"#,
    },
    Rendered {
        case: "parseJson of a top-level string, which is its text",
        template: "#set($p = $util.parseJson($input.params('x-doc')))\
                   {\"upper\":\"$p.toUpperCase()\",\"length\":$p.length()}",
        headers: &[("x-doc", r#""token""#)],
        body: r#"{"upper":"TOKEN","length":5}"#,
    },
    Rendered {
        case: "parseJson of a top-level number, which has no object representation",
        template: "#set($p = $util.parseJson($input.params('x-doc')))\
                   {\"shown\":\"$p\",\"equal\":\"#if($p == '41')yes#{else}no#end\"}",
        headers: &[("x-doc", "41")],
        body: r#"{"shown":"","equal":"no"}"#,
    },
    Rendered {
        case: "parseJson of a top-level boolean, which has none either",
        template: "#set($p = $util.parseJson($input.params('x-doc')))\
                   {\"shown\":\"$p\",\"equal\":\"#if($p == 'true')yes#{else}no#end\"}",
        headers: &[("x-doc", "true")],
        body: r#"{"shown":"","equal":"no"}"#,
    },
    // RULE 4: the alphabets, the padding and the noise $util.base64Decode accepts. The first
    // three rows decode to the same text, which is what makes the SPELLING the only thing that
    // varies; the fourth is a value whose length asks for padding, spelled without it.
    Rendered {
        case: "base64Decode of the standard alphabet, whose 62nd and 63rd characters are + and /",
        template: r#"{"decoded":"$util.base64Decode('YT9+Pz4/')"}"#,
        headers: &[],
        body: r#"{"decoded":"a?~?>?"}"#,
    },
    Rendered {
        case: "base64Decode of the URL-safe alphabet, whose - and _ stand for those two",
        template: r#"{"decoded":"$util.base64Decode('YT9-Pz4_')"}"#,
        headers: &[],
        body: r#"{"decoded":"a?~?>?"}"#,
    },
    Rendered {
        case: "base64Decode of the same URL-safe value carrying non-alphabet noise",
        template: r#"{"decoded":"$util.base64Decode('YT9- Pz4_*')"}"#,
        headers: &[],
        body: r#"{"decoded":"a?~?>?"}"#,
    },
    Rendered {
        case: "base64Decode of a URL-safe value whose padding was left off",
        template: r#"{"decoded":"$util.base64Decode('YT9-Pw')"}"#,
        headers: &[],
        body: r#"{"decoded":"a?~?"}"#,
    },
];

/// RULES 2, 3 and 4: see the module docs.
#[tokio::test]
async fn a_response_template_renders_the_values_the_call_carries_and_the_ones_it_does_not() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "rest-rendered-values").await;
    for (index, row) in RENDERED.iter().enumerate() {
        let resource = resource_under(&gateway, &api, &root, &route_of(index)).await;
        mock_route(&gateway, &api, &resource, row.template).await;
    }
    let deployment = deployment_of(&gateway, &api).await;
    create_stage(&gateway, &api, &deployment).await;

    for (index, row) in RENDERED.iter().enumerate() {
        let mut headers = vec![("content-type", JSON)];
        headers.extend_from_slice(row.headers);
        let answered = invoke(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/{}", route_of(index)),
            &headers,
            "",
        )
        .await;
        assert_eq!(
            (answered.status, answered.body.as_str()),
            (200, row.body),
            "case {:?}: expected 200 {:?}, got {} {:?}",
            row.case,
            row.body,
            answered.status,
            answered.body
        );
    }
}

/// The document the `MOCK` of the response-parameter case answers, which its own response
/// parameters are then mapped from.
const ANSWERED_DOCUMENT: &str = r#"{"statusCode": 200, "ticket": {"ref": "r-7"}}"#;

/// RULE 5: see the module docs — a response parameter mapped from the backend body, whole and
/// by a JSON expression, including one naming a field the body does not carry.
#[tokio::test]
async fn a_response_parameter_maps_the_body_the_integration_answered() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "rest-response-body-mapping").await;
    let resource = resource_under(&gateway, &api, &root, "ticket").await;
    put_method(
        &gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        &gateway,
        &api,
        &resource,
        "GET",
        json!({ "type": "MOCK", "requestTemplates": { JSON: ANSWERED_DOCUMENT } }),
    )
    .await;
    method_response(
        &gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({
            "responseParameters": {
                "method.response.header.X-Whole-Body": true,
                "method.response.header.X-Ticket": true,
                "method.response.header.X-Absent-Field": false,
            }
        }),
    )
    .await;
    integration_response(
        &gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({
            "responseParameters": {
                "method.response.header.X-Whole-Body": "integration.response.body",
                "method.response.header.X-Ticket": "integration.response.body.ticket.ref",
                "method.response.header.X-Absent-Field": "integration.response.body.nope",
            },
            "responseTemplates": { JSON: r#"{"served":true}"# },
        }),
    )
    .await;
    let deployment = deployment_of(&gateway, &api).await;
    create_stage(&gateway, &api, &deployment).await;

    let answered = invoke_without_body(&gateway, &api, "GET", &format!("/{STAGE}/ticket"), &[]).await;
    assert_eq!(
        answered.status, 200,
        "case the mapped response parameters: expected 200, got {} with {:?}",
        answered.status, answered.body
    );
    /// (case, the header, the value it must carry)
    type Mapped<'a> = (&'a str, &'a str, &'a str);
    let rows: &[Mapped<'_>] = &[
        ("the whole backend body", "x-whole-body", ANSWERED_DOCUMENT),
        ("one field of it", "x-ticket", "r-7"),
        ("a field the body does not carry", "x-absent-field", ""),
    ];
    for (case, header, expected) in rows {
        let got = answered.header(header);
        assert_eq!(
            got,
            Some(*expected),
            "case {case:?}: expected {header} to carry {expected:?}, got {got:?}"
        );
    }
}

/// The route of the BACKEND api that reports what the integration request carried.
const BACKEND_ROUTE: &str = "seen";

/// The stage the backend api is deployed to.
const BACKEND_STAGE: &str = "back";

/// The BACKEND api of the request-parameter case: one `MOCK` `GET` whose integration response
/// reports the header and the query-string value the integration request carried.
async fn reporting_backend(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "rest-request-body-backend").await;
    let resource = resource_under(gateway, &api, &root, BACKEND_ROUTE).await;
    put_method(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "type": "MOCK", "requestTemplates": { JSON: r#"{"statusCode": 200}"# } }),
    )
    .await;
    method_response(gateway, &api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({
            "responseTemplates": {
                JSON: concat!(
                    r#"{"sku":"$input.params('x-sku')","#,
                    r#""qty":"$input.params('qty')","#,
                    r#""absent":"$input.params('x-absent')"}"#,
                ),
            },
        }),
    )
    .await;
    let deployment = deployment_of(gateway, &api).await;
    let answer = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/stages"),
            Some(json!({ "stageName": BACKEND_STAGE, "deploymentId": deployment })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case CreateStage({BACKEND_STAGE}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    api
}

/// RULE 6: see the module docs — a field of the client's body mapped into the integration
/// request's own header and query string, and a path naming no field of it.
#[tokio::test]
async fn an_integration_request_parameter_maps_a_field_of_the_request_body() {
    let gateway = Gateway::new();
    let backend = reporting_backend(&gateway).await;
    let (api, root) = create_api(&gateway, "rest-request-body-mapping").await;
    let resource = resource_under(&gateway, &api, &root, "order").await;
    put_method(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({
            "type": "HTTP",
            "httpMethod": "GET",
            "uri": format!(
                "https://{host}/{BACKEND_STAGE}/{BACKEND_ROUTE}",
                host = invoke_authority(&backend)
            ),
            "requestParameters": {
                "integration.request.header.x-sku": "method.request.body.line.sku",
                "integration.request.querystring.qty": "method.request.body.line.count",
                "integration.request.header.x-absent": "method.request.body.line.missing",
            },
            "requestTemplates": { JSON: r#"{"forwarded":true}"# },
        }),
    )
    .await;
    method_response(&gateway, &api, &resource, "POST", "200", json!({})).await;
    integration_response(
        &gateway,
        &api,
        &resource,
        "POST",
        "200",
        json!({ "selectionPattern": "" }),
    )
    .await;
    let deployment = deployment_of(&gateway, &api).await;
    create_stage(&gateway, &api, &deployment).await;

    let answered = invoke(
        &gateway,
        &api,
        "POST",
        &format!("/{STAGE}/order"),
        &[("content-type", JSON)],
        r#"{"line":{"sku":"sku-1","count":3}}"#,
    )
    .await;
    let case = "a header and a query value mapped from the body";
    let document = answered_document(case, answered.status, &answered.body);
    assert_eq!(
        document,
        json!({ "sku": "sku-1", "qty": "3", "absent": "" }),
        "case {case:?}: expected the backend to report the fields the body carried, got \
         {document}"
    );
}

/// RULE 7: see the module docs — the text a path parameter binds is the segment as sent.
#[tokio::test]
async fn a_path_parameter_binds_the_segment_the_request_line_carried() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "rest-path-parameter-binding").await;
    let docs = resource_under(&gateway, &api, &root, "docs").await;
    let named = resource_under(&gateway, &api, &docs, "{name}").await;
    mock_route(
        &gateway,
        &api,
        &named,
        r#"{"name":"$input.params('name')","route":"$context.resourcePath"}"#,
    )
    .await;
    let deployment = deployment_of(&gateway, &api).await;
    create_stage(&gateway, &api, &deployment).await;

    // The rows vary what the rule generalises over: WHICH character the segment escapes (the
    // path separator, a space), and a segment carrying no escape at all.
    let rows: &[(&str, &str)] = &[
        ("a%2Fb", "a%2Fb"),
        ("a%20b", "a%20b"),
        ("plain", "plain"),
    ];
    for (sent, bound) in rows {
        let answered = invoke(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/docs/{sent}"),
            &[("content-type", JSON)],
            "",
        )
        .await;
        let case = format!("the segment {sent:?}");
        let document = answered_document(&case, answered.status, &answered.body);
        assert_eq!(
            document,
            json!({ "name": bound, "route": "/docs/{name}" }),
            "case {case:?}: expected the segment bound as {bound:?}, got {document}"
        );
    }
}

/// RULE 8: see the module docs — the envelope a mapping expression this service cannot read is
/// refused in, on both sides of a mapping.
#[tokio::test]
async fn a_mapping_source_outside_the_grammar_is_refused_in_the_validators_envelope() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "rest-mapping-source-refusals").await;
    let resource = resource_under(&gateway, &api, &root, "refused").await;
    put_method(
        &gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    method_response(
        &gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({ "responseParameters": { "method.response.header.X-Ticket": true } }),
    )
    .await;

    // The SOURCES each side admits, and the one neither does. The rows vary what the rule
    // generalises over: which side of the mapping carries the source, and which form it takes.
    let integration_of = |source: &str| {
        json!({
            "type": "HTTP",
            "httpMethod": "GET",
            "uri": "https://backend.example.com/orders",
            "requestParameters": { "integration.request.header.x-ticket": source },
        })
    };
    let request_sources: &[(&str, &str, bool)] = &[
        ("the body taken whole", "method.request.body", true),
        ("one field of the body", "method.request.body.ticket.ref", true),
        ("a static value", "'fixed'", true),
        ("a context value", "context.requestId", true),
        ("a stage variable", "stageVariables.tier", true),
        (
            "a source of the method the grammar does not name",
            "method.request.payload.ticket.ref",
            false,
        ),
    ];
    for (case, source, accepted) in request_sources {
        let answer = gateway
            .call(
                "PUT",
                &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
                Some(integration_of(source)),
            )
            .await;
        if *accepted {
            assert_eq!(
                answer.status, 201,
                "case the request source {case:?}: expected 201, got {} with {:?}",
                answer.status, answer.body
            );
            continue;
        }
        assert_failure(
            &answer,
            400,
            "BadRequestException",
            &format!("the request source {case:?}"),
        );
        let message = string_member(&answer.body, "message", case);
        assert_eq!(
            message,
            invalid_mapping_expression(source),
            "case the request source {case:?}: expected the validator's envelope, got \
             {message:?}"
        );
    }

    let response_sources: &[(&str, &str, bool)] = &[
        ("the backend body taken whole", "integration.response.body", true),
        (
            "one field of the backend body",
            "integration.response.body.ticket.ref",
            true,
        ),
        ("a static value", "'fixed'", true),
        (
            "a source of the backend answer the grammar does not name",
            "integration.response.payload.ticket.ref",
            false,
        ),
    ];
    for (case, source, accepted) in response_sources {
        let answer = gateway
            .call(
                "PUT",
                &format!(
                    "/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"
                ),
                Some(json!({
                    "responseParameters": { "method.response.header.X-Ticket": source },
                })),
            )
            .await;
        if *accepted {
            assert_eq!(
                answer.status, 201,
                "case the response source {case:?}: expected 201, got {} with {:?}",
                answer.status, answer.body
            );
            continue;
        }
        assert_failure(
            &answer,
            400,
            "BadRequestException",
            &format!("the response source {case:?}"),
        );
        let message = string_member(&answer.body, "message", case);
        assert_eq!(
            message,
            invalid_mapping_expression(source),
            "case the response source {case:?}: expected the validator's envelope, got \
             {message:?}"
        );
    }
}
