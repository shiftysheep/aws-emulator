// SPDX-License-Identifier: CC0-1.0

//! What a deployment does with an `AWS::ApiGatewayV2::*` declaration that STATES the resource's
//! own read-only identifier, end to end over the awsQuery wire and read back in API Gateway v2
//! itself.
//!
//! RULE under test: **for a resource that lives inside an API Gateway v2 api and whose
//! identifier that service ASSIGNS, the type publishes that identifier as a read-only property;
//! a declaration stating it is sent to API Gateway v2 nowhere, and which identity the stack then
//! publishes for the resource is the TYPE's own classification: a type whose provider deploys
//! the declaration WITHOUT the property leaves the identity the id that service MINTED, and one
//! that keeps the declared value makes that value the identity. Either way the collection inside
//! the api holds exactly one resource, under the MINTED id, so a declared value a provider kept
//! names nothing there.** `Ref`, the type's own `<Type>Id` attribute and
//! `DescribeStackResource` all report the one identity in force.
//!
//! Why it matters: a stack's `Ref` and `PhysicalResourceId` are what a client compares against
//! its template and what a consumer resource is wired to. Reporting an identity the type's
//! provider does not publish either deploys a template that breaks in the account (where the
//! declared value names nothing) or rolls back a template the account deploys.
//!
//! The rows differ along what the rule generalises over: the TYPE inside the api (an authorizer,
//! a deployment, an integration, a route, a model — every type of the family whose create
//! answers an identifier of its own), each with the classification its own provider publishes,
//! and the FORM of the declared value (a well-formed six-character id that service never minted,
//! a shorter one, one carrying upper case, and a value that is no identifier at all). Each row is
//! driven twice: with the identifier stated and, as the control, with it left out, where the
//! physical id is the one API Gateway v2 minted.
//!
//! The second half of the rule is what such a template then does. A route guarded by `Ref` of an
//! authorizer that carries a declared identifier — a type whose provider KEEPS it — names an
//! authorizer the api does not hold, so that resource fails and the stack rolls back, publishing
//! no outputs, while the same stack without the declared identifier deploys and the route is
//! guarded by the minted id. A route whose `Target` reads `Fn::GetAtt` of an INTEGRATION that
//! carries a declared identifier — a type whose provider DROPS it — is wired to the id API
//! Gateway v2 minted, so that stack deploys.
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

/// Which identity a type's own provider publishes for a resource whose declaration states the
/// type's read-only identifier property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Identity {
    /// The value the DECLARATION stated: the provider keeps it as the resource's physical id.
    Declared,
    /// The identifier API Gateway v2 MINTED: the provider deploys the declaration without the
    /// property, so there is no declared value to keep.
    Minted,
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
    /// The identity the type's provider publishes for such a declaration.
    identity: Identity,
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
            identity: Identity::Declared,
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
            identity: Identity::Declared,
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
            // `AWS::ApiGatewayV2::Integration` is the type whose provider deploys the
            // declaration WITHOUT its read-only identifier, so the identity is the minted id.
            identity: Identity::Minted,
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
            identity: Identity::Declared,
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
            identity: Identity::Declared,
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

/// The resources API Gateway v2 itself reports in one collection of one api, each projected onto
/// the members named — the one walk of such a listing every reader below shares.
///
/// A member the item does not carry reads as the empty string, so a row always holds one entry
/// per name asked for and a caller can compare whole rows.
async fn listed_members(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    collection: &str,
    members: &[&str],
) -> Vec<Vec<String>> {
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
                .map(|item| {
                    members
                        .iter()
                        .map(|member| {
                            item.get(*member)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        })
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The identifiers API Gateway v2 itself reports for the resources in one collection of one api.
async fn listed_ids(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    collection: &str,
    id_member: &str,
) -> Vec<String> {
    listed_members(router, case, api_id, collection, &[id_member])
        .await
        .into_iter()
        .filter_map(|row| row.into_iter().next())
        .filter(|identifier| !identifier.is_empty())
        .collect()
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
async fn a_declared_read_only_identifier_resolves_to_the_identity_the_type_publishes() {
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

        // API Gateway v2 holds the resource under the identifier IT minted, which is not the
        // declared value whichever identity the type publishes.
        let listed = listed_ids(&router, case, &api_id, row.collection, row.id_member).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the api to hold exactly one resource in {}, got {listed:?}",
            row.collection
        );
        let stated = row.stated.to_string();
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

        // What the stack reports for the resource — through `Ref`, through the type's own
        // identifier attribute and through the resource's record — is the ONE identity its
        // type's provider publishes.
        let reported = (
            physical_id(&router, case, row.stack, CHILD).await,
            output_value(&described, "ChildRef").unwrap_or_default(),
            output_value(&described, "ChildAttr").unwrap_or_default(),
        );
        let identity = match row.identity {
            Identity::Declared => stated.clone(),
            Identity::Minted => listed[0].clone(),
        };
        assert_eq!(
            reported,
            (identity.clone(), identity.clone(), identity.clone()),
            "case {case:?}: expected {:?} of the {} to be the identity in force",
            row.identity,
            row.id_property
        );

        // ...and the declared value names nothing in the api, which is what makes a template
        // pointing another resource at a KEPT one fail in the account.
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

/// The logical ids the integration templates below declare.
const SOCKET: &str = "Socket";
const ECHO: &str = "Echo";
const FALLBACK: &str = "Fallback";

/// What a WebSocket api's `$default` route is: the route key a frame that matched no other
/// route is served by.
const DEFAULT_ROUTE_KEY: &str = "$default";

/// The sentence API Gateway v2 answers a read of an integration no api holds with, which is
/// what a declared `IntegrationId` names after such a stack deploys
/// (`GetIntegration` -> `NotFoundException`, HTTP 404).
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// A WebSocket api, a `MOCK` integration of it whose declaration STATES `IntegrationId`, and
/// the `$default` route wired to that integration by `Fn::GetAtt` of the very same property —
/// the consumer whose target is decided by which identity the stack publishes.
fn integration_template(stated: Option<&str>, description: &str) -> String {
    let mut integration = json!({
        "ApiId": { "Ref": SOCKET },
        "IntegrationType": "MOCK",
        "Description": description,
    });
    if let Some(identifier) = stated {
        integration["IntegrationId"] = json!(identifier);
    }
    json!({
        "Resources": {
            SOCKET: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": "stated-integration-id-api",
                    "ProtocolType": WEBSOCKET,
                    "RouteSelectionExpression": "$request.body.op",
                },
            },
            ECHO: { "Type": "AWS::ApiGatewayV2::Integration", "Properties": integration },
            FALLBACK: {
                "Type": "AWS::ApiGatewayV2::Route",
                "Properties": {
                    "ApiId": { "Ref": SOCKET },
                    "RouteKey": DEFAULT_ROUTE_KEY,
                    "Target": {
                        "Fn::Join": [
                            "/",
                            ["integrations", { "Fn::GetAtt": [ECHO, "IntegrationId"] }],
                        ],
                    },
                },
            },
        },
        "Outputs": {
            "SocketId": { "Value": { "Ref": SOCKET } },
            "EchoRef": { "Value": { "Ref": ECHO } },
            "EchoAttr": { "Value": { "Fn::GetAtt": [ECHO, "IntegrationId"] } },
        },
    })
    .to_string()
}

/// Every integration of one api as `(identifier, type, description)`, read through API Gateway
/// v2's own `GetIntegrations`.
async fn listed_integrations(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
) -> Vec<(String, String, String)> {
    listed_members(
        router,
        case,
        api_id,
        "integrations",
        &["integrationId", "integrationType", "description"],
    )
    .await
    .into_iter()
    .map(|row| (row[0].clone(), row[1].clone(), row[2].clone()))
    .collect()
}

/// Every route of one api as `(route key, target)`, read through `GetRoutes`.
async fn listed_routes(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
) -> Vec<(String, String)> {
    listed_members(router, case, api_id, "routes", &["routeKey", "target"])
        .await
        .into_iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect()
}

#[tokio::test]
async fn a_declared_integration_identifier_leaves_the_minted_id_in_force() {
    // The second half of the rule for the type whose provider DROPS the declared identifier: a
    // stack that states one deploys, everything the stack publishes for the integration is the
    // id API Gateway v2 minted, the api holds that one integration with the declaration's own
    // type and description, the declared value names nothing, and the route wired to the stack's
    // `Fn::GetAtt` of the property carries the minted id.
    //
    // The rows differ along the FORM of the declared value, which the rule generalises over:
    // a well-formed id of the shape that service mints, a shorter one, one carrying upper case,
    // and a value that is no identifier at all.
    let rows: &[(&str, &str, &str)] = &[
        (
            "a well-formed id that service never minted",
            "apigwv2-integration-id-well-formed",
            "a1b2c3d",
        ),
        (
            "an id shorter than the shape that service mints",
            "apigwv2-integration-id-short",
            "ech0",
        ),
        (
            "an id carrying upper case",
            "apigwv2-integration-id-upper",
            "INT1234",
        ),
        (
            "a value that is no identifier at all",
            "apigwv2-integration-id-not-an-id",
            "not-an-integration-id",
        ),
    ];
    for (case, stack, stated) in rows {
        let router = router();
        let description = format!("the integration {stack} declares");
        let (code, body) = create_stack(
            &router,
            stack,
            &integration_template(Some(stated), &description),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the declaration is valid — got {code} \
             {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack naming an IntegrationId to deploy, got {settled:?} \
             with the stack's own account {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );
        let described = settled_stack(case, &router, REGION, stack).await;
        let api_id = output_value(&described, "SocketId").unwrap_or_default();

        // The api holds exactly the one integration, under the id API Gateway v2 minted, with
        // the type and the description the declaration stated.
        let integrations = listed_integrations(&router, case, &api_id).await;
        assert_eq!(
            integrations.len(),
            1,
            "case {case:?}: expected the api to hold exactly one integration, got \
             {integrations:?}"
        );
        let (minted, integration_type, reported) = integrations[0].clone();
        assert_eq!(
            (integration_type.as_str(), reported.as_str()),
            ("MOCK", description.as_str()),
            "case {case:?}: expected the declaration's own type and description, got \
             {integrations:?}"
        );
        assert_ne!(
            minted, *stated,
            "case {case:?}: expected API Gateway v2 to mint an identifier of its own"
        );

        // ...which is what the stack publishes for the resource, three ways over.
        let reported = (
            physical_id(&router, case, stack, ECHO).await,
            output_value(&described, "EchoRef").unwrap_or_default(),
            output_value(&described, "EchoAttr").unwrap_or_default(),
        );
        assert_eq!(
            reported,
            (minted.clone(), minted.clone(), minted.clone()),
            "case {case:?}: expected the minted {minted:?} to be the identity in force, not the \
             declared {stated:?}"
        );

        // ...the declared value names no integration of the api at all...
        let (code, refused) = read_status(&router, &api_id, "integrations", stated).await;
        assert_eq!(
            (code, refused.get("message").and_then(Value::as_str)),
            (404, Some(NO_SUCH_INTEGRATION)),
            "case {case:?}: expected the declared {stated:?} to name no integration, got {code} \
             with {refused}"
        );

        // ...and the route the template wired to `Fn::GetAtt` of the property carries it.
        let routes = listed_routes(&router, case, &api_id).await;
        assert_eq!(
            routes,
            vec![(
                DEFAULT_ROUTE_KEY.to_string(),
                format!("integrations/{minted}")
            )],
            "case {case:?}: expected the declared route to target the minted integration"
        );
    }
}

#[tokio::test]
async fn an_integration_identifier_left_out_is_the_one_api_gateway_minted() {
    // The control: the same stack with no `IntegrationId` stated, which deploys to exactly the
    // same identity — the declared value changing nothing is the whole of the rule.
    let case = "the same stack with the integration's identifier left out";
    let stack = "apigwv2-integration-id-control";
    let description = "the integration the control declares";
    let router = router();
    let (code, body) =
        create_stack(&router, stack, &integration_template(None, description), &[]).await;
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
    let api_id = output_value(&described, "SocketId").unwrap_or_default();
    let integrations = listed_integrations(&router, case, &api_id).await;
    assert_eq!(
        integrations.len(),
        1,
        "case {case:?}: expected the api to hold exactly one integration, got {integrations:?}"
    );
    let minted = integrations[0].0.clone();
    let reported = (
        physical_id(&router, case, stack, ECHO).await,
        output_value(&described, "EchoRef").unwrap_or_default(),
        output_value(&described, "EchoAttr").unwrap_or_default(),
    );
    assert_eq!(
        reported,
        (minted.clone(), minted.clone(), minted.clone()),
        "case {case:?}: expected the minted {minted:?} to be the identity in force"
    );
    let routes = listed_routes(&router, case, &api_id).await;
    assert_eq!(
        routes,
        vec![(
            DEFAULT_ROUTE_KEY.to_string(),
            format!("integrations/{minted}")
        )],
        "case {case:?}: expected the declared route to target the minted integration"
    );
}
