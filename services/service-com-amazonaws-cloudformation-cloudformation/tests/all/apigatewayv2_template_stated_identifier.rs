// SPDX-License-Identifier: CC0-1.0

//! What a deployment does with an `AWS::ApiGatewayV2::*` declaration that STATES the resource's
//! own read-only identifier, end to end over the awsQuery wire and read back in API Gateway v2
//! itself.
//!
//! RULE under test: **for a resource that lives inside an API Gateway v2 api and whose
//! identifier that service ASSIGNS, the type publishes that identifier as a read-only property;
//! a declaration stating it is sent to API Gateway v2 nowhere and is not reconciled with the
//! identifier that service minted — CloudFormation KEEPS the declared value as the resource's
//! physical id, which is what `Ref`, the type's own `<Type>Id` attribute and
//! `DescribeStackResource` report, while the collection inside the api holds exactly one
//! resource under the MINTED id and the declared value names nothing there.**
//!
//! Why it matters: the declared value must name NOTHING, so a template that (wrongly) points
//! another resource at it fails in the account. With the identifier reconciled instead, such a
//! template deploys clean here and breaks there, and anything comparing a stack's `Ref` or
//! `PhysicalResourceId` against the template reads a different value than AWS reports.
//!
//! The rows differ along what the rule generalises over: the TYPE inside the api (an authorizer,
//! a deployment, an integration, a route, a model — every type of the family whose create
//! answers an identifier of its own) and the FORM of the declared value (a well-formed
//! six-character id that service never minted, a shorter one, one carrying upper case, and a
//! value that is no identifier at all). Each row is driven twice: with the identifier stated and,
//! as the control, with it left out, where the physical id is the one API Gateway v2 minted.
//!
//! The second half of the rule is what such a template then does: a route guarded by `Ref` of
//! an authorizer that carries a declared identifier names an authorizer the api does not hold, so
//! that resource fails and the stack rolls back, publishing no outputs — while the same stack
//! without the declared identifier deploys and the route is guarded by the minted id.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::{
    call, create_stack, member, router, settled_stack, settled_stack_status, stack_event_reasons,
    xml_blocks, xml_text, xml_texts, REGION,
};
use crate::stack_lifecycle::output_value;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids the templates below declare their resources under.
const API: &str = "Api";
const CHILD: &str = "Child";
const SUPPORT: &str = "Integ";

/// The two values `ProtocolType` takes (`CreateApi$ProtocolType`: `HTTP | WEBSOCKET`).
const HTTP: &str = "HTTP";
const WEBSOCKET: &str = "WEBSOCKET";

/// A Lambda authorizer's `AuthorizerUri`, which a `REQUEST` authorizer of an HTTP api requires.
fn authorizer_uri() -> String {
    format!(
        "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
         arn:aws:lambda:{REGION}:000000000000:function:authorize/invocations"
    )
}

/// One row: a type inside an api whose identifier API Gateway v2 assigns, and the identifier a
/// template states for it.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The type the row declares beside the api.
    resource_type: &'static str,
    /// The type's own read-only identifier property, as the type's schema publishes it.
    id_property: &'static str,
    /// The member API Gateway v2's own read of the resource reports that identifier under.
    id_member: &'static str,
    /// The last segment of the collection the resource lives in, as its operations' URIs spell
    /// it.
    collection: &'static str,
    /// The api's protocol, which decides what its children may be.
    protocol: &'static str,
    /// The identifier the template STATES for the resource.
    stated: &'static str,
    /// The resources the row's child needs beside the api, as an object of declarations keyed
    /// by logical id — the empty object for a child that needs none. The child is declared
    /// `DependsOn` every one of them.
    supporting: fn() -> Value,
    /// The child's own properties, beside the `ApiId` that addresses the api and the identifier
    /// the row states.
    properties: fn() -> Value,
}

/// A `MOCK` integration of a WebSocket api and the `$default` route wired to it: what a
/// deployment of such an api needs before API Gateway v2 will release one, since a WebSocket api
/// serves a frame only through the target of the route that matched it.
fn websocket_plumbing() -> Value {
    json!({
        SUPPORT: {
            "Type": "AWS::ApiGatewayV2::Integration",
            "Properties": { "ApiId": { "Ref": API }, "IntegrationType": "MOCK" },
        },
        "Route": {
            "Type": "AWS::ApiGatewayV2::Route",
            "Properties": {
                "ApiId": { "Ref": API },
                "RouteKey": "$default",
                "Target": { "Fn::Join": ["/", ["integrations", { "Ref": SUPPORT }]] },
            },
        },
    })
}

/// A proxying integration of an HTTP api, which the route rows target.
fn http_proxy_integration() -> Value {
    json!({
        "Type": "AWS::ApiGatewayV2::Integration",
        "Properties": {
            "ApiId": { "Ref": API },
            "IntegrationType": "HTTP_PROXY",
            "IntegrationMethod": "GET",
            "IntegrationUri": "https://backend.example.com/orders",
            "PayloadFormatVersion": "1.0",
        },
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an authorizer stating a well-formed id that service never minted",
            stack: "apigwv2-stated-id-authorizer",
            resource_type: "AWS::ApiGatewayV2::Authorizer",
            id_property: "AuthorizerId",
            id_member: "authorizerId",
            collection: "authorizers",
            protocol: HTTP,
            stated: "wv8tmp",
            supporting: || json!({}),
            properties: || {
                json!({
                    "Name": "stated-id-authorizer",
                    "AuthorizerType": "REQUEST",
                    "AuthorizerUri": authorizer_uri(),
                    "AuthorizerPayloadFormatVersion": "2.0",
                    "IdentitySource": ["$request.header.Authorization"],
                })
            },
        },
        Row {
            case: "a deployment stating a shorter id of its own",
            stack: "apigwv2-stated-id-deployment",
            resource_type: "AWS::ApiGatewayV2::Deployment",
            id_property: "DeploymentId",
            id_member: "deploymentId",
            collection: "deployments",
            protocol: WEBSOCKET,
            stated: "qx7t",
            supporting: websocket_plumbing,
            properties: || json!({ "Description": "the snapshot the template names" }),
        },
        Row {
            case: "an integration stating an id carrying upper case",
            stack: "apigwv2-stated-id-integration",
            resource_type: "AWS::ApiGatewayV2::Integration",
            id_property: "IntegrationId",
            id_member: "integrationId",
            collection: "integrations",
            protocol: HTTP,
            stated: "INT1234",
            supporting: || json!({}),
            properties: || {
                json!({
                    "IntegrationType": "HTTP_PROXY",
                    "IntegrationMethod": "POST",
                    "IntegrationUri": "https://backend.example.com/one",
                    "PayloadFormatVersion": "1.0",
                })
            },
        },
        Row {
            case: "a route stating a value that is no identifier at all",
            stack: "apigwv2-stated-id-route",
            resource_type: "AWS::ApiGatewayV2::Route",
            id_property: "RouteId",
            id_member: "routeId",
            collection: "routes",
            protocol: HTTP,
            stated: "not-a-route-id",
            supporting: || json!({ SUPPORT: http_proxy_integration() }),
            properties: || {
                json!({
                    "RouteKey": "GET /orders",
                    "Target": { "Fn::Join": ["/", ["integrations", { "Ref": SUPPORT }]] },
                })
            },
        },
        Row {
            case: "a model stating a well-formed id of its own",
            stack: "apigwv2-stated-id-model",
            resource_type: "AWS::ApiGatewayV2::Model",
            id_property: "ModelId",
            id_member: "modelId",
            collection: "models",
            // "Currently, Models are not permitted for APIs with a protocol type of HTTP": a
            // model is a WebSocket api's.
            protocol: WEBSOCKET,
            stated: "m0d3l7",
            supporting: || json!({}),
            properties: || {
                json!({
                    "Name": "StatedIdModel",
                    "ContentType": "application/json",
                    "Schema": { "type": "object", "title": "Order" },
                })
            },
        },
    ]
}

/// One row's template: the api, whatever the child needs beside it, and the child — carrying the
/// identifier the row states where `stated` says so.
fn template(row: &Row, stated: Option<&str>) -> String {
    let mut properties = (row.properties)();
    if let Value::Object(declared) = &mut properties {
        declared.insert("ApiId".to_string(), json!({ "Ref": API }));
        if let Some(identifier) = stated {
            declared.insert(row.id_property.to_string(), json!(identifier));
        }
    }
    let mut api = json!({
        "Name": format!("{}-api", row.stack),
        "ProtocolType": row.protocol,
    });
    if row.protocol == WEBSOCKET {
        api["RouteSelectionExpression"] = json!("$request.body.action");
    }
    let mut resources = Map::new();
    resources.insert(
        API.to_string(),
        json!({ "Type": "AWS::ApiGatewayV2::Api", "Properties": api }),
    );
    let mut child = json!({ "Type": row.resource_type, "Properties": properties });
    let supporting = (row.supporting)();
    if let Some(declared) = supporting.as_object().filter(|declared| !declared.is_empty()) {
        for (logical_id, declaration) in declared {
            resources.insert(logical_id.clone(), declaration.clone());
        }
        // The child is created after everything it is wired to: a deployment of a WebSocket api
        // is refused while a route of it names no target, and a route's target has to exist.
        let after: Vec<String> = declared.keys().cloned().collect();
        child["DependsOn"] = json!(after);
    }
    resources.insert(CHILD.to_string(), child);
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {
            "ApiId": { "Value": { "Ref": API } },
            "ChildRef": { "Value": { "Ref": CHILD } },
            "ChildAttr": { "Value": { "Fn::GetAtt": [CHILD, row.id_property] } },
        },
    })
    .to_string()
}

/// The `PhysicalResourceId` the stack reports for one of its logical resources.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource({logical_id}) to answer 200, got {code} \
         {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// The identifiers API Gateway v2 itself reports for the resources in one collection of one api.
async fn listed_ids(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    collection: &str,
    id_member: &str,
) -> Vec<String> {
    let (code, listed) =
        apigateway(router, "GET", &format!("/v2/apis/{api_id}/{collection}")).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the {collection} of {api_id} to be readable, got {code} with \
         {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get(id_member).and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The status API Gateway v2 answers a read of one resource of a collection with.
async fn read_status(
    router: &MultiServiceRouter,
    api_id: &str,
    collection: &str,
    identifier: &str,
) -> (u16, Value) {
    apigateway(
        router,
        "GET",
        &format!("/v2/apis/{api_id}/{collection}/{identifier}"),
    )
    .await
}

#[tokio::test]
async fn a_declared_read_only_identifier_is_the_resources_physical_id() {
    for row in rows() {
        let router = router();
        let case = row.case;
        let (code, body) = create_stack(&router, row.stack, &template(&row, Some(row.stated)), &[])
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the declaration is valid — got {code} \
             {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy, got {settled:?} with the stack's own \
             account {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let api_id = output_value(&described, "ApiId").unwrap_or_default();

        // What the stack reports for the resource is the value the TEMPLATE stated — through
        // `Ref`, through the type's own identifier attribute and through the resource's record.
        let reported = (
            physical_id(&router, case, row.stack, CHILD).await,
            output_value(&described, "ChildRef").unwrap_or_default(),
            output_value(&described, "ChildAttr").unwrap_or_default(),
        );
        let stated = row.stated.to_string();
        assert_eq!(
            reported,
            (stated.clone(), stated.clone(), stated.clone()),
            "case {case:?}: expected the declared {} to be the identity in force",
            row.id_property
        );

        // ...while API Gateway v2 holds the resource under the identifier IT minted, which is
        // not the declared value.
        let listed = listed_ids(&router, case, &api_id, row.collection, row.id_member).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the api to hold exactly one resource in {}, got {listed:?}",
            row.collection
        );
        assert_ne!(
            listed[0], stated,
            "case {case:?}: expected API Gateway v2 to mint an identifier of its own, got \
             {listed:?}"
        );
        let (code, answered) = read_status(&router, &api_id, row.collection, &listed[0]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the minted {} to name the resource, got {code} with \
             {answered}",
            listed[0]
        );

        // ...and the declared value names nothing there, which is the whole point of the rule.
        let (code, refused) = read_status(&router, &api_id, row.collection, &stated).await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected the declared {stated:?} to name no resource, got {code} \
             with {refused}"
        );
    }
}

#[tokio::test]
async fn an_identifier_left_out_is_the_one_api_gateway_minted() {
    // The control for every row above: the same declaration WITHOUT the read-only identifier,
    // whose physical id is the one that service assigned.
    for row in rows() {
        let router = router();
        let case = row.case;
        let stack = format!("{}-control", row.stack);
        let (code, body) = create_stack(&router, &stack, &template(&row, None), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the control stack to deploy, got {settled:?} with the \
             stack's own account {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;
        let api_id = output_value(&described, "ApiId").unwrap_or_default();
        let listed = listed_ids(&router, case, &api_id, row.collection, row.id_member).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the api to hold exactly one resource in {}, got {listed:?}",
            row.collection
        );
        let reported = (
            physical_id(&router, case, &stack, CHILD).await,
            output_value(&described, "ChildRef").unwrap_or_default(),
        );
        assert_eq!(
            reported,
            (listed[0].clone(), listed[0].clone()),
            "case {case:?}: expected the identifier API Gateway v2 minted ({:?}) to be the one \
             the stack reports",
            listed[0]
        );
        assert_ne!(
            listed[0], row.stated,
            "case {case:?}: expected the minted identifier to be that service's own, got \
             {listed:?}"
        );
    }
}

/// The logical ids the guarded-route templates declare.
const GUARD: &str = "Guard";
const ORDERS: &str = "Orders";

/// The authorizer this api is guarded by, carrying the identifier the row states.
///
/// A `REQUEST` authorizer, which is the kind that authorizes a route whose `AuthorizationType`
/// is `CUSTOM` — "CUSTOM for using a Lambda authorizer" against "Specify REQUEST for a Lambda
/// function using incoming request parameters".
fn guarded_template(stated: Option<&str>) -> String {
    let mut authorizer = json!({
        "ApiId": { "Ref": API },
        "Name": "guarding-authorizer",
        "AuthorizerType": "REQUEST",
        "AuthorizerUri": authorizer_uri(),
        "AuthorizerPayloadFormatVersion": "2.0",
        "IdentitySource": ["$request.header.Authorization"],
    });
    if let Some(identifier) = stated {
        authorizer["AuthorizerId"] = json!(identifier);
    }
    json!({
        "Resources": {
            API: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": { "Name": "guarded-route-api", "ProtocolType": HTTP },
            },
            SUPPORT: http_proxy_integration(),
            GUARD: { "Type": "AWS::ApiGatewayV2::Authorizer", "Properties": authorizer },
            ORDERS: {
                "Type": "AWS::ApiGatewayV2::Route",
                "Properties": {
                    "ApiId": { "Ref": API },
                    "RouteKey": "GET /orders",
                    "Target": { "Fn::Join": ["/", ["integrations", { "Ref": SUPPORT }]] },
                    "AuthorizationType": "CUSTOM",
                    "AuthorizerId": { "Ref": GUARD },
                },
            },
        },
        "Outputs": {
            "ApiId": { "Value": { "Ref": API } },
            "GuardRef": { "Value": { "Ref": GUARD } },
        },
    })
    .to_string()
}

/// Every event the stack recorded as `(logical id, status)`, oldest first — the service answers
/// them "in reverse chronological order", so the scan is reversed to the order they happened in.
async fn recorded_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    let mut events: Vec<(String, String)> = xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect();
    events.reverse();
    events
}

#[tokio::test]
async fn a_route_guarded_by_a_declared_authorizer_identifier_rolls_the_stack_back() {
    let case = "a route guarded by Ref of an authorizer carrying a declared AuthorizerId";
    let stack = "apigwv2-stated-id-guarded-route";
    let router = router();
    let (code, body) = create_stack(&router, stack, &guarded_template(Some("gu4rd1")), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200 — the declaration is valid — got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack naming an AuthorizerId to roll back, got {settled:?} \
         with the stack's own account {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );

    // A rolled-back stack publishes nothing...
    let described = settled_stack(case, &router, REGION, stack).await;
    let published = xml_texts(&described, "OutputKey");
    assert!(
        published.is_empty(),
        "case {case:?}: expected a rolled-back stack to publish no outputs, got {published:?}"
    );

    // ...and the decisive events are the authorizer created, the route refused, and both taken
    // back, in that order.
    let events = recorded_events(&router, case, stack).await;
    let decisive: Vec<(String, String)> = events
        .iter()
        .filter(|(logical_id, reported)| {
            (logical_id == GUARD || logical_id == ORDERS)
                && [
                    resource_status::CREATE_COMPLETE,
                    resource_status::CREATE_FAILED,
                    resource_status::DELETE_COMPLETE,
                ]
                .contains(&reported.as_str())
        })
        .cloned()
        .collect();
    let expected: Vec<(String, String)> = [
        (GUARD, resource_status::CREATE_COMPLETE),
        (ORDERS, resource_status::CREATE_FAILED),
        (ORDERS, resource_status::DELETE_COMPLETE),
        (GUARD, resource_status::DELETE_COMPLETE),
    ]
    .iter()
    .map(|(logical_id, reported)| ((*logical_id).to_string(), (*reported).to_string()))
    .collect();
    assert_eq!(
        decisive, expected,
        "case {case:?}: expected the rollback's decisive events, got all of {events:?}"
    );
}

#[tokio::test]
async fn a_route_guarded_by_a_minted_authorizer_identifier_deploys() {
    // The control: the same stack with no `AuthorizerId` stated, where `Ref` of the authorizer
    // resolves to the id API Gateway v2 minted and the route it guards is created against it.
    let case = "the same stack with the authorizer's identifier left out";
    let stack = "apigwv2-stated-id-guarded-route-control";
    let router = router();
    let (code, body) = create_stack(&router, stack, &guarded_template(None), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the control stack to deploy, got {settled:?} with the stack's \
         own account {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    let api_id = output_value(&described, "ApiId").unwrap_or_default();
    let guard = output_value(&described, "GuardRef").unwrap_or_default();

    let minted = listed_ids(&router, case, &api_id, "authorizers", "authorizerId").await;
    assert_eq!(
        minted,
        vec![guard.clone()],
        "case {case:?}: expected the stack to publish the authorizer API Gateway v2 minted"
    );
    let routes = listed_ids(&router, case, &api_id, "routes", "routeId").await;
    assert_eq!(
        routes.len(),
        1,
        "case {case:?}: expected the api to hold the one declared route, got {routes:?}"
    );
    let (code, route) = read_status(&router, &api_id, "routes", &routes[0]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the route to be readable, got {code} with {route}"
    );
    assert_eq!(
        route.get("authorizerId").and_then(Value::as_str),
        Some(guard.as_str()),
        "case {case:?}: expected the route to be guarded by the minted authorizer, got {route}"
    );
}
