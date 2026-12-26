// SPDX-License-Identifier: CC0-1.0

//! An API Gateway stage whose method integrates an action of an AWS QUERY api: the whole path a
//! client takes from the stage invoke URL to the IAM record the call reads, across two services
//! on one engine.
//!
//! RULE, in two halves:
//!
//! * a deployed method whose integration is of type `AWS` is served by MAKING the call its `uri`
//!   names against the service that `uri` names — `Integration$uri` gives the form
//!   `arn:aws:apigateway:{region}:{subdomain.service|service}:path|action/{service_api}` — under
//!   the role `Integration$credentials` names, whatever WIRE FORM that service's api takes: an
//!   AWS QUERY api takes its action in the `Action` field and that action's inputs in the other
//!   fields of an `application/x-www-form-urlencoded` body, so the `action` form of the `uri`
//!   names the action and the integration request carries its fields. What the method response
//!   carries is that api's own answer — the document of a success, and the refusal a role whose
//!   policies do not allow the call earns from it — mapped through the integration response
//!   whose `selectionPattern` matches the status it answered, and otherwise through the one
//!   that declares no pattern;
//! * `IntegrationResponse$statusCode` is "the status code that is used to map the integration
//!   response to an existing MethodResponse", so the response an answer selects maps it onto the
//!   METHOD RESPONSE of that status: an integration response naming a status the method declares
//!   no response for maps the answer onto nothing, and the call is answered through the api's own
//!   `API_CONFIGURATION_ERROR` gateway response (`500`, `{"message": "Internal server error"}`)
//!   rather than with that status. Declaring the method response is therefore the step that lets
//!   the backend's own refusal reach the caller under its own status.
//!
//! Two services have to agree for the rule to hold: the role, its policies and the record the
//! call reads are IAM's, and the api, the stage and the mapping are API Gateway's, so both are
//! mounted on one engine. The harness is the sibling suite's, which owns how a stage and a role
//! are made ([`super::apigateway_s3_service_integration`]).
//!
//! The rows vary what the rule generalises over: whether the integration's role may make the
//! call, WHICH mapping the method declares for the status the api answered (the default alone, a
//! patterned response whose status the method declares, and the same patterned response whose
//! status it does not), the SERIALIZATION the caller asks for (this protocol's own XML, and the
//! JSON the same document is serialized as for a caller that asks for it), and which action the
//! `uri` names.

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_s3_service_integration::{
    apigw_ok, emulator, iam_ok, invoke, member, policy, resource, role, Answer, APIGATEWAY_TRUST,
    REGION, STAGE,
};

/// The role the stage READS through its integration — the record every row's call is about.
const SUBJECT_ROLE: &str = "query-integration-subject";

/// The grant that lets the integration's role make the call the rows read, and the one that
/// lets it make another action of the same api instead — so a refusal is about the action this
/// call names rather than about the api.
const READ_GRANT: &str = r#""iam:GetRole","iam:ListRoles""#;
const OTHER_GRANT: &str = r#""iam:ListRoles""#;

/// The name of the SESSION API Gateway opens when it assumes an integration's role, which is the
/// identity a refused call acts as: a role is never acted as directly.
const INTEGRATION_SESSION_NAME: &str = "BackplaneAssumeRoleSession";

/// The code IAM refuses a call the caller may not make under, and the media type the JSON
/// serialization of its documents is asked for and answered under.
const ACCESS_DENIED_CODE: &str = "AccessDenied";
const JSON_MEDIA_TYPE: &str = "application/json";

/// The media type this protocol's own serialization is asked for under.
const XML_MEDIA_TYPE: &str = "text/xml";

/// The body a gateway response answers a call the api's records cannot serve with.
const INTERNAL_SERVER_ERROR: &str = "{\"message\": \"Internal server error\"}";

/// One method of `resource_id` whose integration names the IAM action `action` under
/// `credentials`, with the integration responses `responses` and the method responses
/// `method_responses` declare.
///
/// `RoleName` — the field `GetRole`'s input travels in — is mapped onto the integration request
/// from the method request's own query string, which is what carries the record a row reads from
/// the client to the api.
async fn query_method(
    router: &MultiServiceRouter,
    api: &str,
    resource_id: &str,
    action: &str,
    credentials: &str,
    method_responses: &[&str],
    responses: &[(&str, Option<&str>)],
) {
    let case = format!("GET action/{action} {credentials}");
    apigw_ok(
        router,
        &case,
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET"),
        Some(json!({
            "authorizationType": "NONE",
            "requestParameters": { "method.request.querystring.name": false },
        })),
        201,
    )
    .await;
    apigw_ok(
        router,
        &case,
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration"),
        Some(json!({
            "type": "AWS",
            // `integrationHttpMethod` travels under its `jsonName`, which is what
            // `smithy_query(query="operation",operation="PutIntegration")` reports for it.
            "httpMethod": "POST",
            "uri": format!("arn:aws:apigateway:{REGION}:iam:action/{action}"),
            "credentials": credentials,
            "requestParameters": {
                "integration.request.querystring.RoleName": "method.request.querystring.name",
            },
        })),
        201,
    )
    .await;
    for status in method_responses {
        apigw_ok(
            router,
            &case,
            "PUT",
            &format!("/restapis/{api}/resources/{resource_id}/methods/GET/responses/{status}"),
            Some(json!({})),
            201,
        )
        .await;
    }
    for (status, pattern) in responses {
        let mut response = json!({ "statusCode": status });
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        apigw_ok(
            router,
            &case,
            "PUT",
            &format!(
                "/restapis/{api}/resources/{resource_id}/methods/GET/integration/responses/{status}"
            ),
            Some(response),
            201,
        )
        .await;
    }
}

/// The stage every row is invoked through, answering the api's id and the ARN of the role whose
/// grant withholds the call.
async fn stage_reading_iam(router: &MultiServiceRouter) -> (String, String) {
    // The record the rows read, created through IAM's own API so what the stage serves is what
    // that service holds.
    iam_ok(
        router,
        &format!("CreateRole({SUBJECT_ROLE})"),
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={SUBJECT_ROLE}\
             &AssumeRolePolicyDocument={APIGATEWAY_TRUST}"
        ),
    )
    .await;

    let reader = role(
        router,
        "query-integration-reader",
        APIGATEWAY_TRUST,
        &policy(READ_GRANT, "*"),
    )
    .await;
    let other = role(
        router,
        "query-integration-other",
        APIGATEWAY_TRUST,
        &policy(OTHER_GRANT, "*"),
    )
    .await;

    let api_body = apigw_ok(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "query-api-integration" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api_body, "id");
    let root = member("CreateRestApi", &api_body, "rootResourceId");

    // The default (pattern-less) mapping alone, under each of the two roles.
    let default_only: &[(&str, Option<&str>)] = &[("200", None)];
    let granted = resource(router, &api, &root, "granted").await;
    query_method(
        router,
        &api,
        &granted,
        "GetRole",
        &reader,
        &["200"],
        default_only,
    )
    .await;
    let withheld = resource(router, &api, &root, "withheld").await;
    query_method(
        router,
        &api,
        &withheld,
        "GetRole",
        &other,
        &["200"],
        default_only,
    )
    .await;

    // The default beside a patterned response for the class the api refuses with — once with the
    // method response that status names, once without it.
    let mapped: &[(&str, Option<&str>)] = &[("200", None), ("403", Some(r"4\d{2}"))];
    let class_mapped = resource(router, &api, &root, "class-mapped").await;
    query_method(
        router,
        &api,
        &class_mapped,
        "GetRole",
        &other,
        &["200", "403"],
        mapped,
    )
    .await;
    let class_undeclared = resource(router, &api, &root, "class-undeclared").await;
    query_method(
        router,
        &api,
        &class_undeclared,
        "GetRole",
        &other,
        &["200"],
        mapped,
    )
    .await;

    // Another action of the same api, which names no resource of its own.
    let listed = resource(router, &api, &root, "listed").await;
    query_method(
        router,
        &api,
        &listed,
        "ListRoles",
        &reader,
        &["200"],
        default_only,
    )
    .await;

    apigw_ok(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    (api, other)
}

/// One row: a request to the stage and what the records say it is answered with.
struct Row {
    case: &'static str,
    path: String,
    /// What the caller accepts, where it asks for a serialization in particular.
    accept: Option<&'static str>,
    expected_status: u16,
    /// Text the answer has to carry.
    expected_contains: Vec<String>,
    /// Text it must not: a document of another serialization, or a gateway error standing in
    /// for the api's own answer.
    expected_absent: Vec<String>,
}

/// The sentence IAM refuses a call the integration's role may not make with: the session the
/// call would have been made as, the action it asked for and the clause closing an implicit
/// deny.
fn denial_sentence(role_arn: &str, action: &str) -> String {
    let account = role_arn.split(':').nth(4).unwrap_or_default();
    let name = role_arn.split('/').next_back().unwrap_or_default();
    let session = format!("arn:aws:sts::{account}:assumed-role/{name}/{INTEGRATION_SESSION_NAME}");
    format!(
        "User: {session} is not authorized to perform: {action} on resource: * because no \
         identity-based policy allows the {action} action"
    )
}

/// Every assertion a row's answer has to satisfy.
fn assert_row(row: &Row, answer: &Answer) {
    let body = answer.text();
    assert_eq!(
        answer.status, row.expected_status,
        "case {:?}: expected HTTP {}, got {} with {body:?}",
        row.case, row.expected_status, answer.status
    );
    for expected in &row.expected_contains {
        assert!(
            body.contains(expected.as_str()),
            "case {:?}: expected the answer to carry {expected:?}, got {body:?}",
            row.case
        );
    }
    for absent in &row.expected_absent {
        assert!(
            !body.contains(absent.as_str()),
            "case {:?}: the answer must carry none of {absent:?}, got {body:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_deployed_method_integrating_a_query_api_action_makes_that_call() {
    let router = emulator();
    let (api, other) = stage_reading_iam(&router).await;
    let denied = denial_sentence(&other, "iam:GetRole");

    let rows = vec![
        Row {
            case: "a record the role may read, asked for as this protocol's own XML",
            path: format!("/granted?name={SUBJECT_ROLE}"),
            accept: Some(XML_MEDIA_TYPE),
            expected_status: 200,
            expected_contains: vec![
                "<GetRoleResponse".to_string(),
                format!("<RoleName>{SUBJECT_ROLE}</RoleName>"),
            ],
            expected_absent: vec![INTERNAL_SERVER_ERROR.to_string()],
        },
        Row {
            case: "the same record asked for as JSON, which the api serializes the same document \
                   as",
            path: format!("/granted?name={SUBJECT_ROLE}"),
            accept: Some(JSON_MEDIA_TYPE),
            expected_status: 200,
            expected_contains: vec![
                "\"GetRoleResponse\"".to_string(),
                format!("\"RoleName\":\"{SUBJECT_ROLE}\""),
            ],
            expected_absent: vec!["<GetRoleResponse".to_string()],
        },
        Row {
            case: "a call the role's grant does not allow, mapped by the default response",
            path: format!("/withheld?name={SUBJECT_ROLE}"),
            accept: Some(XML_MEDIA_TYPE),
            // The backend's refusal reaches the caller through the mapping the api declares,
            // which here is the pattern-less response keyed 200.
            expected_status: 200,
            expected_contains: vec![
                format!("<Code>{ACCESS_DENIED_CODE}</Code>"),
                denied.clone(),
            ],
            expected_absent: vec![INTERNAL_SERVER_ERROR.to_string()],
        },
        Row {
            case: "the same call where a patterned response maps the class the api refused with, \
                   and the method declares that status",
            path: format!("/class-mapped?name={SUBJECT_ROLE}"),
            accept: Some(XML_MEDIA_TYPE),
            expected_status: 403,
            expected_contains: vec![
                format!("<Code>{ACCESS_DENIED_CODE}</Code>"),
                denied.clone(),
            ],
            expected_absent: vec![INTERNAL_SERVER_ERROR.to_string()],
        },
        Row {
            case: "the same patterned response where the method declares no method response for \
                   its status",
            path: format!("/class-undeclared?name={SUBJECT_ROLE}"),
            accept: Some(XML_MEDIA_TYPE),
            expected_status: 500,
            expected_contains: vec![INTERNAL_SERVER_ERROR.to_string()],
            // Nothing of the api's own answer reaches a caller whose call mapped to no method
            // response.
            expected_absent: vec![ACCESS_DENIED_CODE.to_string()],
        },
        Row {
            case: "another action of the same api, which names no resource of its own",
            path: "/listed".to_string(),
            accept: Some(XML_MEDIA_TYPE),
            expected_status: 200,
            expected_contains: vec![
                "<ListRolesResponse".to_string(),
                format!("<RoleName>{SUBJECT_ROLE}</RoleName>"),
            ],
            expected_absent: vec![INTERNAL_SERVER_ERROR.to_string()],
        },
    ];

    for row in &rows {
        let headers: Vec<(&str, &str)> = row
            .accept
            .map(|accept| vec![("accept", accept)])
            .unwrap_or_default();
        let answer = invoke(&router, &api, "GET", &row.path, &headers, Bytes::new()).await;
        assert_row(row, &answer);
    }

    // The record the stage reads is IAM's own: a role that service does not hold is answered the
    // refusal IT words, relayed through the same mapping rather than invented here.
    let absent = invoke(
        &router,
        &api,
        "GET",
        "/granted?name=query-integration-absent",
        &[("accept", XML_MEDIA_TYPE)],
        Bytes::new(),
    )
    .await;
    assert!(
        absent.text().contains("NoSuchEntity"),
        "a role IAM holds nothing under must be answered that service's own refusal, got {} with \
         {:?}",
        absent.status,
        absent.text()
    );
}
