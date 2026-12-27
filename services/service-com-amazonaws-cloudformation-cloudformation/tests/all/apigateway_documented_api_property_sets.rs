// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::ApiGateway::*` declaration may CARRY, for the three types of that service
//! whose schema states few enough properties for this emulator to hold the set in full — the
//! documentation snapshot, the documentation part and the gateway response — end to end over
//! CloudFormation's awsQuery wire.
//!
//! Two rules, one per test:
//!
//! 1. **A resource type's schema states its properties, so a declaration carrying a member that
//!    schema states none for is one no handler of the type could be given: the pre-deployment
//!    validation reports it before anything is provisioned — a `PROPERTY_VALIDATION` result,
//!    `FAILED`, handled by `FAIL`, reading `Unsupported property [<member>]` at that member's
//!    own `/Resources/<logical id>/Properties/<member>` — and the stack rolls back with nothing
//!    created.** A declaration every member of which the schema states is deployed as written.
//! 2. **A property that schema marks READ-ONLY is still a member of the type, so the stage
//!    above passes it; what the type's own HANDLER does with it is the handler's, and a gateway
//!    response's refuses the declaration — the resource fails with that handler's own clause
//!    `<Property> is a read only property`, classified `InvalidRequest`.**
//!
//! The rows of the first test differ along what the rule generalises over: WHICH of the three
//! types the declaration is of, and what kind of member the schema does not state (the tags
//! none of these types publishes a property for, a misspelling of a property the type does
//! have, and the owning API's own spelling of one) — plus the control rows, whose declarations
//! carry only members their schema states and are really created in API Gateway.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::{
    call, create_stack, member, quoted_and_class, router, settled_stack, xml_blocks, xml_text,
    REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids every template below declares: the api, and the record of it under test.
const API: &str = "Api";
const RECORD: &str = "Record";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's contract. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under ("Validation errors - Failures from
/// CloudFormation Early Validations").
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The `HandlerErrorCode` class a provider reports a refused REQUEST under. Source: the model's
/// `HandlerErrorCode` enum, through `state::provisioning::HANDLER_ERROR_INVALID_REQUEST`.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The three types under test, as a template declares them.
const DOCUMENTATION_VERSION: &str = "AWS::ApiGateway::DocumentationVersion";
const DOCUMENTATION_PART: &str = "AWS::ApiGateway::DocumentationPart";
const GATEWAY_RESPONSE: &str = "AWS::ApiGateway::GatewayResponse";

/// The documentation content a declared part carries, which is beside the point of every row.
const CONTENT: &str = r#"{"description":"the api as documented"}"#;

/// One row: the type declared, the properties it carries beside the api, and the member the
/// validation must report as unsupported — `None` for a declaration it deploys.
struct Row {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    properties: fn() -> Value,
    unsupported: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a documentation version carrying tags, which the type publishes no property \
                   for",
            stack: "apigateway-version-tags",
            resource_type: DOCUMENTATION_VERSION,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "DocumentationVersion": "2024-05-01",
                    "Tags": [{"Key": "team", "Value": "ops"}],
                })
            },
            unsupported: Some("Tags"),
        },
        Row {
            case: "a documentation version carrying tags beside every member its schema states",
            stack: "apigateway-version-tags-and-all",
            resource_type: DOCUMENTATION_VERSION,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "DocumentationVersion": "2024-05-01",
                    "Description": "the published snapshot",
                    "StageName": "prod",
                    "Tags": {"team": "ops"},
                })
            },
            unsupported: Some("Tags"),
        },
        Row {
            case: "a documentation version misspelling the version it is taken under",
            stack: "apigateway-version-misspelled",
            resource_type: DOCUMENTATION_VERSION,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "DocumentationVersions": "2024-05-01",
                })
            },
            unsupported: Some("DocumentationVersions"),
        },
        Row {
            case: "a documentation part carrying tags",
            stack: "apigateway-part-tags",
            resource_type: DOCUMENTATION_PART,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "Location": {"Type": "API"},
                    "Properties": CONTENT,
                    "Tags": [{"Key": "team", "Value": "ops"}],
                })
            },
            unsupported: Some("Tags"),
        },
        Row {
            case: "a gateway response carrying the owning API's own spelling of its status code",
            stack: "apigateway-response-api-member",
            resource_type: GATEWAY_RESPONSE,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "ResponseType": "DEFAULT_4XX",
                    "statusCode": "404",
                })
            },
            unsupported: Some("statusCode"),
        },
        Row {
            case: "a documentation version carrying only members its schema states",
            stack: "apigateway-version-control",
            resource_type: DOCUMENTATION_VERSION,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "DocumentationVersion": "2024-05-01",
                    "Description": "the published snapshot",
                })
            },
            unsupported: None,
        },
        Row {
            case: "a documentation part carrying only members its schema states",
            stack: "apigateway-part-control",
            resource_type: DOCUMENTATION_PART,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "Location": {"Type": "API"},
                    "Properties": CONTENT,
                })
            },
            unsupported: None,
        },
        Row {
            case: "a gateway response carrying only members its schema states",
            stack: "apigateway-response-control",
            resource_type: GATEWAY_RESPONSE,
            properties: || {
                json!({
                    "RestApiId": {"Ref": API},
                    "ResponseType": "DEFAULT_4XX",
                    "StatusCode": "404",
                    "ResponseTemplates": {"application/json": "{\"message\":\"refused\"}"},
                })
            },
            unsupported: None,
        },
    ]
}

/// The template one row deploys: one REST API, and the record of it the row declares.
fn template(stack: &str, resource_type: &str, properties: Value) -> String {
    json!({
        "Resources": {
            API: {
                "Type": "AWS::ApiGateway::RestApi",
                "Properties": {
                    "Name": stack,
                    "EndpointConfiguration": {"Types": ["REGIONAL"]},
                },
            },
            RECORD: {"Type": resource_type, "Properties": properties},
        },
    })
    .to_string()
}

/// Every validation result one operation recorded, as the fields a client reads off it.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<Vec<String>> {
    let (code, events) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {events}"
    );
    xml_blocks(&events, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| {
            [
                "LogicalResourceId",
                "ResourceType",
                "EventType",
                "ValidationName",
                "ValidationStatus",
                "ValidationFailureMode",
                "ValidationStatusReason",
                "ValidationPath",
            ]
            .iter()
            .map(|field| xml_text(event, field).unwrap_or_default())
            .collect()
        })
        .collect()
}

/// The `ResourceStatusReason` of every `CREATE_FAILED` event about the declared record.
async fn record_failures(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(RECORD)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .map(|event| xml_text(event, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// The ids of the REST APIs this account holds, read through API Gateway's own wire: a
/// validation failure provisions nothing, so there must be none.
async fn api_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (code, listed) = apigateway(router, "GET", "/restapis").await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetRestApis must answer 200, got {code} {listed}"
    );
    listed
        .get("item")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_member_these_types_do_not_have_fails_the_validation() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration.
        let router = router();
        let body = template(row.stack, row.resource_type, (row.properties)());

        let (code, created) = create_stack(&router, row.stack, &body, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let expected_status = match row.unsupported {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?} \
             ({described})"
        );

        let results = validation_results(&router, case, row.stack).await;
        let expected_results: Vec<Vec<String>> = row
            .unsupported
            .map(|property| {
                vec![vec![
                    RECORD.to_string(),
                    row.resource_type.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    "FAILED".to_string(),
                    "FAIL".to_string(),
                    format!("Unsupported property [{property}]"),
                    format!("/Resources/{RECORD}/Properties/{property}"),
                ]]
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got \
             {results:?}"
        );

        let held = api_ids(&router, case).await;
        match row.unsupported {
            // The stage runs before provisioning, so not even the api beside the judged
            // resource was asked for.
            Some(_) => assert_eq!(
                held,
                Vec::<String>::new(),
                "case {case:?}: expected nothing to be provisioned, got {held:?}"
            ),
            None => assert_eq!(
                held.len(),
                1,
                "case {case:?}: expected the api the declaration deploys, got {held:?}"
            ),
        }
    }
}

#[tokio::test]
async fn a_gateway_responses_read_only_id_is_refused_by_its_own_handler() {
    // (case, the value the declaration states for the read-only property)
    let rows: &[(&str, Value)] = &[
        (
            "the identifier API Gateway addresses the customization by",
            json!("a1b2c3d4e5:DEFAULT_4XX"),
        ),
        ("a value that is no identifier at all", json!("not-an-id")),
        ("a value that is not even text", json!(7)),
    ];
    for (case, stated) in rows {
        let router = router();
        let stack = "gateway-response-read-only-id";
        let mut properties = json!({
            "RestApiId": {"Ref": API},
            "ResponseType": "DEFAULT_4XX",
            "StatusCode": "404",
        });
        properties["Id"] = stated.clone();
        let body = template(stack, GATEWAY_RESPONSE, properties);

        let (code, created) = create_stack(&router, stack, &body, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to roll back, got {settled:?} ({described})"
        );

        // The read-only member is no member the type does not have, so the pre-deployment
        // stage passes it: what refuses the declaration is the TYPE's own handler.
        let results = validation_results(&router, case, stack).await;
        assert_eq!(
            results,
            Vec::<Vec<String>>::new(),
            "case {case:?}: expected no pre-deployment validation result, got {results:?}"
        );
        let failures = record_failures(&router, case, stack).await;
        let reported: Vec<(String, String)> = failures
            .iter()
            .map(|reason| quoted_and_class(case, reason))
            .collect();
        assert_eq!(
            reported,
            vec![(
                "Id is a read only property".to_string(),
                INVALID_REQUEST.to_string()
            )],
            "case {case:?}: expected exactly one CREATE_FAILED carrying the handler's own \
             read-only clause, got {failures:?}"
        );
    }
}
