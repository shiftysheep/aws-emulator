// SPDX-License-Identifier: CC0-1.0

//! Every operation this service models, addressed end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, the front door,
//! deserialization, the handler and the persisted state — the same path a client takes.
//!
//! THE RULE UNDER TEST: the front door serves this service's WHOLE modelled operation set —
//! the table lists every operation the model declares, because the rule the door applies is
//! read off the addressed operation's input schema and so needs no decision per operation —
//! and every operation it serves is answered by a handler that computes its answer from this
//! crate's state. So a request a modelled operation admits, addressed at resources this
//! emulator holds, comes back as the success that operation's model declares, and never as
//! the "not implemented" channel's HTTP 501 `NotImplemented`.
//!
//! The rows are the twenty-five operations the model declares, with the HTTP method and the
//! URI of each taken from `smithy_query(query="digest")`. They span what the rule generalises
//! over: the operation, the HTTP method (`GET`, `POST`, `PUT`, `PATCH`, `DELETE`), whether
//! the request carries a body at all, which resource it addresses (the workspace record, its
//! API keys, its service accounts and their tokens, its permissions, its licence, its tags,
//! and the account-wide collections), and whether the answer is a synchronous `200`, the `204`
//! of an output structure with no members, or a `202` accepting a change still in flight.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::WORKSPACE_ACTIVE;
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The status and the wire code the "scaffolded, not implemented" channel answers with: the
/// answer no operation of this service may give, because every one of them is written.
/// Source: `crate::scaffolded`, which renders that channel as HTTP 501 `NotImplemented`.
const NOT_IMPLEMENTED_STATUS: u16 = 501;
const NOT_IMPLEMENTED_CODE: &str = "NotImplemented";

/// The `LicenseType` whose association this service serves. Source:
/// `smithy_query(query="shape", shape="LicenseType")` — the value set is
/// `["ENTERPRISE", "ENTERPRISE_FREE_TRIAL"]`.
const ENTERPRISE: &str = "ENTERPRISE";

/// The Grafana Labs token an enterprise licence association carries, in the header the model
/// binds `AssociateLicense$grafanaToken` to.
const GRAFANA_TOKEN: &str = "glc-workspace-token-0001";
const GRAFANA_TOKEN_HEADER: &str = "grafana-token";

/// How long a case waits for a status the clock owes a workspace before giving up, and how
/// often it looks again. Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }
}

async fn call_with_headers(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "grafana.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    call_with_headers(router, method, uri, body, &[]).await
}

/// The members `CreateWorkspace` requires, and the IAM role a `CUSTOMER_MANAGED` workspace
/// must hold.
fn minimal_create() -> Value {
    json!({
        "accountAccessType": "CURRENT_ACCOUNT",
        "permissionType": "CUSTOMER_MANAGED",
        "authenticationProviders": ["AWS_SSO"],
        "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
    })
}

/// Look again until the workspace reports `status`, the way a client acting right after an
/// accepted change has to. Bounded by a deadline, not by a sleep of a fixed length.
async fn await_status(router: &MultiServiceRouter, id: &str, status: &str, case: &str) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"].as_str() == Some(status) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: workspace {id} never reached {status}, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `{resourceArn}` path segment of `/tags/{resourceArn}`: a NON-greedy single segment, so
/// a client percent-encodes every character the segment cannot carry, exactly as an AWS SDK
/// sends it.
fn tags_uri(arn: &str) -> String {
    let encoded = percent_encoding::utf8_percent_encode(arn, percent_encoding::NON_ALPHANUMERIC);
    format!("/tags/{encoded}")
}

/// The resources the rows are addressed at: a settled workspace, and the API key, service
/// account and service-account token it holds, so the rows that read or remove one of those
/// have something to work on.
struct Fixture {
    workspace: String,
    key_name: String,
    account: String,
    token: String,
}

/// Create a workspace, let it settle, and give it one API key, one service account and one
/// token of that account.
async fn fixture(router: &MultiServiceRouter) -> Fixture {
    let created = call(router, "POST", "/workspaces", Some(minimal_create())).await;
    assert_eq!(
        created.status, 202,
        "the fixture create must be accepted, got {} with {:?}",
        created.status, created.body
    );
    let workspace = created.body["workspace"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWorkspace must answer an id: {:?}", created.body))
        .to_string();
    await_status(router, &workspace, WORKSPACE_ACTIVE, "the fixture workspace").await;

    let key_name = "served-by-the-door".to_string();
    let key = call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/apikeys"),
        Some(json!({"keyName": key_name, "keyRole": "ADMIN", "secondsToLive": 3_600})),
    )
    .await;
    assert_eq!(
        key.status, 200,
        "the fixture API key must be created, got {} with {:?}",
        key.status, key.body
    );

    let account = call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/serviceaccounts"),
        Some(json!({"name": "served-by-the-door", "grafanaRole": "ADMIN"})),
    )
    .await;
    assert_eq!(
        account.status, 200,
        "the fixture service account must be created, got {} with {:?}",
        account.status, account.body
    );
    let account_id = account.body["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must answer an account id: {:?}", account.body))
        .to_string();

    let token = call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/serviceaccounts/{account_id}/tokens"),
        Some(json!({"name": "served-by-the-door", "secondsToLive": 3_600})),
    )
    .await;
    assert_eq!(
        token.status, 200,
        "the fixture token must be created, got {} with {:?}",
        token.status, token.body
    );
    let token_id = token.body["serviceAccountToken"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must answer a token id: {:?}", token.body))
        .to_string();

    Fixture {
        workspace,
        key_name,
        account: account_id,
        token: token_id,
    }
}

/// One operation of the model, as a request this emulator admits.
struct Row {
    /// The operation's modelled name, which is also the routing key the table is keyed by.
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    headers: Vec<(&'static str, &'static str)>,
    /// The status this operation answers a success with: the operation's `@http` code, which
    /// is 200 where the model states none — except the two tag writes, whose output structure
    /// has no members and which this service answers with `204 No Content`
    /// (`crate::service::no_content_framing`, pinned by `resource_tags`).
    success: u16,
    /// Whether an accepted answer leaves a change in flight that the next row waits out.
    in_flight: bool,
}

/// Every operation the model declares, in an order that gives each row something to work on:
/// the reads and the synchronous writes first, then the calls that accept a change the
/// workspace is still settling, with the removal of the workspace itself last.
fn rows(fixture: &Fixture) -> Vec<Row> {
    let Fixture {
        workspace,
        key_name,
        account,
        token,
    } = fixture;
    let arn = format!(
        "arn:aws:grafana:eu-west-1:{}:/workspaces/{workspace}",
        ::engine::emulator_account_id()
    );
    let tags = tags_uri(&arn);

    vec![
        Row {
            operation: "CreateWorkspace",
            method: "POST",
            uri: "/workspaces".to_string(),
            body: Some(minimal_create()),
            headers: Vec::new(),
            success: 202,
            in_flight: false,
        },
        Row {
            operation: "ListWorkspaces",
            method: "GET",
            uri: "/workspaces".to_string(),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "ListVersions",
            method: "GET",
            uri: "/versions".to_string(),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "DescribeWorkspace",
            method: "GET",
            uri: format!("/workspaces/{workspace}"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "DescribeWorkspaceAuthentication",
            method: "GET",
            uri: format!("/workspaces/{workspace}/authentication"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "DescribeWorkspaceConfiguration",
            method: "GET",
            uri: format!("/workspaces/{workspace}/configuration"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "ListPermissions",
            method: "GET",
            uri: format!("/workspaces/{workspace}/permissions"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "UpdatePermissions",
            method: "PATCH",
            uri: format!("/workspaces/{workspace}/permissions"),
            body: Some(json!({
                "updateInstructionBatch": [{
                    "action": "ADD",
                    "role": "EDITOR",
                    "users": [{"id": "11111111-2222-3333-4444-555555555555", "type": "SSO_USER"}],
                }],
            })),
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "CreateWorkspaceApiKey",
            method: "POST",
            uri: format!("/workspaces/{workspace}/apikeys"),
            body: Some(
                json!({"keyName": "minted-by-the-row", "keyRole": "VIEWER", "secondsToLive": 600}),
            ),
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "DeleteWorkspaceApiKey",
            method: "DELETE",
            uri: format!("/workspaces/{workspace}/apikeys/{key_name}"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "CreateWorkspaceServiceAccount",
            method: "POST",
            uri: format!("/workspaces/{workspace}/serviceaccounts"),
            body: Some(json!({"name": "minted-by-the-row", "grafanaRole": "VIEWER"})),
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "ListWorkspaceServiceAccounts",
            method: "GET",
            uri: format!("/workspaces/{workspace}/serviceaccounts"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "CreateWorkspaceServiceAccountToken",
            method: "POST",
            uri: format!("/workspaces/{workspace}/serviceaccounts/{account}/tokens"),
            body: Some(json!({"name": "minted-by-the-row", "secondsToLive": 600})),
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "ListWorkspaceServiceAccountTokens",
            method: "GET",
            uri: format!("/workspaces/{workspace}/serviceaccounts/{account}/tokens"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "DeleteWorkspaceServiceAccountToken",
            method: "DELETE",
            uri: format!("/workspaces/{workspace}/serviceaccounts/{account}/tokens/{token}"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "DeleteWorkspaceServiceAccount",
            method: "DELETE",
            uri: format!("/workspaces/{workspace}/serviceaccounts/{account}"),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "TagResource",
            method: "POST",
            uri: tags.clone(),
            body: Some(json!({"tags": {"env": "dev"}})),
            headers: Vec::new(),
            success: 204,
            in_flight: false,
        },
        Row {
            operation: "ListTagsForResource",
            method: "GET",
            uri: tags.clone(),
            body: None,
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "UntagResource",
            method: "DELETE",
            uri: format!("{tags}?tagKeys=env"),
            body: None,
            headers: Vec::new(),
            success: 204,
            in_flight: false,
        },
        Row {
            operation: "UpdateWorkspaceAuthentication",
            method: "POST",
            uri: format!("/workspaces/{workspace}/authentication"),
            body: Some(json!({"authenticationProviders": ["AWS_SSO"]})),
            headers: Vec::new(),
            success: 200,
            in_flight: false,
        },
        Row {
            operation: "UpdateWorkspaceConfiguration",
            method: "PUT",
            uri: format!("/workspaces/{workspace}/configuration"),
            body: Some(json!({"configuration": "{\"written\":\"by-the-row\"}"})),
            headers: Vec::new(),
            success: 202,
            in_flight: true,
        },
        Row {
            operation: "UpdateWorkspace",
            method: "PUT",
            uri: format!("/workspaces/{workspace}"),
            body: Some(json!({"workspaceName": "written-by-the-row"})),
            headers: Vec::new(),
            success: 202,
            in_flight: true,
        },
        Row {
            operation: "AssociateLicense",
            method: "POST",
            uri: format!("/workspaces/{workspace}/licenses/{ENTERPRISE}"),
            body: None,
            headers: vec![(GRAFANA_TOKEN_HEADER, GRAFANA_TOKEN)],
            success: 202,
            in_flight: true,
        },
        Row {
            operation: "DisassociateLicense",
            method: "DELETE",
            uri: format!("/workspaces/{workspace}/licenses/{ENTERPRISE}"),
            body: None,
            headers: Vec::new(),
            success: 202,
            in_flight: true,
        },
        Row {
            operation: "DeleteWorkspace",
            method: "DELETE",
            uri: format!("/workspaces/{workspace}"),
            body: None,
            headers: Vec::new(),
            success: 202,
            in_flight: false,
        },
    ]
}

/// THE RULE: every operation this service models is served behind the front door by a written
/// handler — so a request its model admits, addressed at resources this emulator holds, is
/// answered with the success that operation's model declares, and none of them answers the 501
/// of an operation nobody has written.
#[tokio::test]
async fn every_modelled_operation_is_answered_by_a_written_handler() {
    let router = emulator();
    let held = fixture(&router).await;
    let rows = rows(&held);
    assert_eq!(
        rows.len(),
        25,
        "the model declares 25 operations (smithy_query(query=\"digest\")), so the table must \
         ask all 25, got {}",
        rows.len()
    );

    for row in rows {
        let Row {
            operation,
            method,
            uri,
            body,
            headers,
            success,
            in_flight,
        } = row;
        let answered = call_with_headers(&router, method, &uri, body, &headers).await;
        let code = answered.error_code().to_string();

        assert_ne!(
            answered.status, NOT_IMPLEMENTED_STATUS,
            "case {operation:?}: no operation of this service is unwritten, so none may answer \
             {NOT_IMPLEMENTED_STATUS}, got {} with {:?}",
            answered.status, answered.body
        );
        assert_ne!(
            code, NOT_IMPLEMENTED_CODE,
            "case {operation:?}: no operation of this service is unwritten, so none may answer \
             {NOT_IMPLEMENTED_CODE:?}, got {:?}",
            answered.body
        );

        // The request each row carries is one this operation's model admits, addressed at
        // resources this emulator holds, so the handler behind the door answers it with the
        // success the model declares and no error at all.
        assert_eq!(
            (answered.status, code.as_str()),
            (success, ""),
            "case {operation:?}: expected the modelled success {success} and no error code, got \
             {} with {:?}",
            answered.status,
            answered.body
        );

        if in_flight {
            await_status(&router, &held.workspace, WORKSPACE_ACTIVE, operation).await;
        }
    }
}
