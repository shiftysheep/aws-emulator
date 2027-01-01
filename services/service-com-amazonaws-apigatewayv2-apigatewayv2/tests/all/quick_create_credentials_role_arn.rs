// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the FORM the quick-create `CredentialsArn` of an api has to take.
//!
//! The rule, one level above the recorded case (a WebSocket api created with a `Target` and the
//! caller pass-through credentials form):
//!
//! > `CreateApi$CredentialsArn` names an IAM ROLE — "to specify an IAM Role for API Gateway to
//! > assume, use the role's Amazon Resource Name (ARN)" — so a value that is not a role's name
//! > is refused `400 BadRequestException` `Invalid role ARN`, with no api created. The one
//! > other value the member may carry is the fixed pass-through form the member documents
//! > ("to require that the caller's identity be passed through from the request, specify
//! > arn:aws:iam::*:user/*"), and that is a property of the integration quick create BUILDS: it
//! > is admitted on an HTTP api, whose quick create builds one, and not on an api of a protocol
//! > that synthesizes no integration at all.
//!
//! The rows span what the rule generalises over: the ARN's own shape (a role of this account,
//! a role under a path, a role of another account, an IAM user, a resource of another service,
//! a value that is no ARN), whether the request carries the member at all, and the protocol of
//! the api being created.
//!
//! WHAT quick create builds from a `Target` is `quick_create_servable_set`'s rule, and that a
//! WebSocket api's quick-create members configure nothing is `quick_create_is_http_only`'s;
//! this suite holds only the form the credentials value is read as.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The modelled error every refusal below carries, its status, and the status an accepted
/// create answers.
const BAD_REQUEST: &str = "BadRequestException";
const REFUSED: u16 = 400;
const CREATED: u16 = 201;

/// The sentence a value that is not a role's name is refused with: fixed text in full.
const INVALID_ROLE_ARN: &str = "Invalid role ARN";

/// The quick-create target every row carries — "for HTTP integrations, specify a fully
/// qualified URL" (`CreateApi$Target`) — so every row is a quick-create request.
const TARGET: &str = "https://example.com/inventory";

/// The route selection expression a WebSocket api is created with.
const SOCKET_ROUTE_SELECTION: &str = "$request.body.action";

/// The caller pass-through form `CreateApi$CredentialsArn` documents.
const PASS_THROUGH: &str = "arn:aws:iam::*:user/*";

/// One row: the credentials the request carries, and whether a create of each protocol takes
/// them.
struct Row {
    case: &'static str,
    /// `None` for a request that carries no credentials at all.
    credentials: Option<String>,
    admitted_for_http: bool,
    admitted_for_websocket: bool,
}

fn rows() -> Vec<Row> {
    let account = engine::emulator_account_id();
    vec![
        Row {
            case: "no credentials at all",
            credentials: None,
            admitted_for_http: true,
            admitted_for_websocket: true,
        },
        Row {
            case: "a role of this account",
            credentials: Some(format!("arn:aws:iam::{account}:role/apigw-quick-create")),
            admitted_for_http: true,
            admitted_for_websocket: true,
        },
        Row {
            case: "a role under a path",
            credentials: Some(format!("arn:aws:iam::{account}:role/service-role/apigw")),
            admitted_for_http: true,
            admitted_for_websocket: true,
        },
        Row {
            case: "a role of another account",
            credentials: Some("arn:aws:iam::123456789012:role/apigw".to_string()),
            admitted_for_http: true,
            admitted_for_websocket: true,
        },
        Row {
            // The recorded case: the pass-through form on an api that builds no integration.
            case: "the documented caller pass-through form",
            credentials: Some(PASS_THROUGH.to_string()),
            admitted_for_http: true,
            admitted_for_websocket: false,
        },
        Row {
            case: "an IAM user",
            credentials: Some("arn:aws:iam::123456789012:user/engineer".to_string()),
            admitted_for_http: false,
            admitted_for_websocket: false,
        },
        Row {
            case: "a resource of another service",
            credentials: Some(
                "arn:aws:lambda:us-east-1:123456789012:function:handler".to_string(),
            ),
            admitted_for_http: false,
            admitted_for_websocket: false,
        },
        Row {
            case: "a bare role name",
            credentials: Some("apigw-quick-create".to_string()),
            admitted_for_http: false,
            admitted_for_websocket: false,
        },
        Row {
            case: "an ARN naming no resource",
            credentials: Some("arn:aws:iam::123456789012:role/".to_string()),
            admitted_for_http: false,
            admitted_for_websocket: false,
        },
    ]
}

/// How many apis the store holds, through `GetApis` — what a refused create must not change.
async fn stored_api_count(emulator: &MultiServiceRouter) -> usize {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    assert_eq!(status, 200, "GetApis must answer 200, got {status} {body}");
    body["items"].as_array().map(Vec::len).unwrap_or_default()
}

/// Whether the store holds an api called `name`, through `GetApis`: what "no API with that name
/// is created" is read back as.
async fn holds_an_api_named(emulator: &MultiServiceRouter, name: &str) -> bool {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    assert_eq!(status, 200, "GetApis must answer 200, got {status} {body}");
    body["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .any(|item| item.get("name").and_then(Value::as_str) == Some(name))
        })
        .unwrap_or(false)
}

/// RULE: a quick-create `CredentialsArn` names a role, with the documented pass-through form
/// admitted only where an integration that performs it is built; a refused create leaves no api
/// of that name behind.
#[tokio::test]
async fn quick_create_credentials_name_a_role() {
    let emulator = emulator();
    for row in rows() {
        for (protocol_type, admitted) in [
            ("HTTP", row.admitted_for_http),
            ("WEBSOCKET", row.admitted_for_websocket),
        ] {
            let case = format!("{} on a {protocol_type} api", row.case);
            let name = format!("quick-create-credentials-{}", case.replace(' ', "-"));
            let mut request = json!({
                "name": name,
                "protocolType": protocol_type,
                "target": TARGET
            });
            if protocol_type == "WEBSOCKET" {
                request["routeSelectionExpression"] = json!(SOCKET_ROUTE_SELECTION);
            }
            if let Some(credentials) = row.credentials.as_deref() {
                request["credentialsArn"] = json!(credentials);
            }

            let before = stored_api_count(&emulator).await;
            let (status, answered) = call(&emulator, "POST", "/v2/apis", Some(request)).await;
            if !admitted {
                assert_eq!(
                    status, REFUSED,
                    "case {case:?}: expected {REFUSED}, got {status} {answered}"
                );
                assert_eq!(
                    error_code(&answered),
                    BAD_REQUEST,
                    "case {case:?}: expected {BAD_REQUEST}, got {answered}"
                );
                assert_eq!(
                    answered.get("message").and_then(Value::as_str),
                    Some(INVALID_ROLE_ARN),
                    "case {case:?}: expected the sentence {INVALID_ROLE_ARN:?}, got {answered}"
                );
                assert!(
                    !holds_an_api_named(&emulator, &name).await,
                    "case {case:?}: a refused create must leave no api of that name behind"
                );
                assert_eq!(
                    stored_api_count(&emulator).await,
                    before,
                    "case {case:?}: a refused create must mint nothing"
                );
                continue;
            }
            assert_eq!(
                status, CREATED,
                "case {case:?}: CreateApi must answer {CREATED}, got {status} {answered}"
            );
            // The api is read back through its own reader, so what the row proves is a record
            // and not an echo.
            let api_id = as_str(&answered, "apiId");
            let (status, read) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetApi must answer 200, got {status} {read}"
            );
            assert_eq!(
                read.get("name").and_then(Value::as_str),
                Some(name.as_str()),
                "case {case:?}: GetApi must report the api the create minted, got {read}"
            );
        }
    }
}

/// RULE: the credentials an HTTP api's quick create was given are what the integration it built
/// is invoked with — the value is stored on that integration, not merely accepted.
#[tokio::test]
async fn an_admitted_role_reaches_the_integration_quick_create_built() {
    let emulator = emulator();
    let case = "an HTTP api quick-created with a role";
    let role = format!("arn:aws:iam::{}:role/apigw-quick-create", engine::emulator_account_id());
    let (status, created) = call(
        &emulator,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": "quick-create-credentials-stored",
            "protocolType": "HTTP",
            "target": TARGET,
            "credentialsArn": role
        })),
    )
    .await;
    assert_eq!(
        status, CREATED,
        "case {case:?}: CreateApi must answer {CREATED}, got {status} {created}"
    );
    let api_id = as_str(&created, "apiId");
    let (status, integrations) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{api_id}/integrations"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetIntegrations must answer 200, got {status} {integrations}"
    );
    let items = integrations["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: quick create builds one integration, got {integrations}"
    );
    assert_eq!(
        items[0].get("credentialsArn").and_then(Value::as_str),
        Some(role.as_str()),
        "case {case:?}: the integration carries the credentials the create named, got \
         {integrations}"
    );
}
