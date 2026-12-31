// SPDX-License-Identifier: CC0-1.0

//! The CHALLENGE-session window an app client holds across updates, over the
//! wire, driven exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE under test, one level above the recorded case (one update of one app
//! client configured with the top of the range, read back twice):
//!
//! > `UpdateUserPoolClient` applies the `AuthSessionValidity` the request names
//! > and leaves the app client with the window it already holds when the request
//! > names none, so every later read reports the minutes the last request that
//! > named them asked for — and the service default only for an app client no
//! > request ever named them on.
//!
//! `AuthSessionValidity` is "the duration, in minutes, of that session token"
//! with `range 3..15`
//! (`smithy_query(query="doc",shape="UserPoolClientType",member="AuthSessionValidity")`),
//! and an app client that never named it holds the bottom of that range
//! (`app_client_validity_defaults.rs`). The window is the one member this
//! operation does not put back to its default, which is why each row also reads
//! `RefreshTokenValidity` back: the same update omits it, and it DOES go back to
//! the 30 days every app client that configures none holds, so the rule is about
//! this member rather than a merge of the whole request.
//!
//! The rows span what the rule generalises over: the window the app client was
//! CREATED with (none, and each published bound of the range with a value between
//! them), whether an update NAMES one, which direction it moves the window, and
//! how many updates run in sequence.
//!
//! Each assertion names the case it is about and reports the value it saw.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The `AuthSessionValidity`, in minutes, an app client that named none holds:
/// the bottom of the member's modelled 3..15 range.
const DEFAULT_WINDOW_MINUTES: i64 = 3;

/// The `RefreshTokenValidity` every app client that configures none holds, which
/// an update that names none puts back: "Amazon Cognito overrides the value with
/// the default value of 30 days"
/// (`smithy_query(query="doc",shape="UserPoolClientType",member="RefreshTokenValidity")`).
const DEFAULT_REFRESH_TOKEN_VALIDITY: i64 = 30;

/// The `RefreshTokenValidity` every row's app client is CREATED with, so the
/// update that names no member can be seen putting it back to its default.
const CREATED_REFRESH_TOKEN_VALIDITY: i64 = 10;

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(engine),
    );
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(case: &str, router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The app client `client_id` names, as `DescribeUserPoolClient` renders it.
async fn described_client(
    case: &str,
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
) -> Value {
    ok(
        case,
        router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
    )
    .await["UserPoolClient"]
        .clone()
}

/// A request body carrying `ids` and, when `window` names one, the
/// `AuthSessionValidity` it asks for.
fn request_with_window(ids: &[(&str, &str)], window: Option<i64>) -> Value {
    let mut body: Map<String, Value> = Map::new();
    for (member, value) in ids {
        body.insert((*member).to_string(), json!(value));
    }
    if let Some(minutes) = window {
        body.insert("AuthSessionValidity".to_string(), json!(minutes));
    }
    Value::Object(body)
}

/// One row: the window the app client is created with, and the sequence of
/// updates run against it, each paired with the window every read must report
/// afterwards.
struct Row {
    case: &'static str,
    /// The `AuthSessionValidity` the CREATE asks for, or `None` for a create
    /// that names none.
    created: Option<i64>,
    /// Each update in order: the `AuthSessionValidity` it names (`None` when it
    /// names none), and the window the app client must hold once it ran.
    updates: Vec<(Option<i64>, i64)>,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "created with no window, updated naming none: the default stands",
            created: None,
            updates: vec![(None, DEFAULT_WINDOW_MINUTES)],
        },
        Row {
            case: "created at the top of the range, updated naming none: the window survives",
            created: Some(15),
            updates: vec![(None, 15)],
        },
        Row {
            case: "created at the bottom, raised to the top, then updated naming none",
            created: Some(3),
            updates: vec![(Some(15), 15), (None, 15)],
        },
        Row {
            case: "created at the top, lowered to the bottom, then updated naming none",
            created: Some(15),
            updates: vec![(Some(3), 3), (None, 3)],
        },
        Row {
            case: "created with no window, raised between the bounds, then left alone twice",
            created: None,
            updates: vec![(Some(9), 9), (None, 9), (None, 9)],
        },
        Row {
            case: "created between the bounds, moved to each bound in turn",
            created: Some(9),
            updates: vec![(Some(3), 3), (Some(15), 15), (None, 15)],
        },
    ]
}

/// The `AuthSessionValidity` a rendered app client carries.
fn window_of(case: &str, reader: &str, client: &Value) -> i64 {
    client
        .get("AuthSessionValidity")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} must render AuthSessionValidity, got {client}")
        })
}

#[tokio::test]
async fn an_update_keeps_the_challenge_window_it_does_not_name() {
    let router = router();
    let user_pool_id = ok(
        "the fixture pool",
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "challenge-window-pool" }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let client_name = format!("challenge-window-client-{index}");
        let mut create = request_with_window(
            &[("UserPoolId", &user_pool_id), ("ClientName", &client_name)],
            row.created,
        );
        create
            .as_object_mut()
            .expect("the create body is an object")
            .insert(
                "RefreshTokenValidity".to_string(),
                json!(CREATED_REFRESH_TOKEN_VALIDITY),
            );
        let created = ok(case, &router, "CreateUserPoolClient", &create).await["UserPoolClient"]
            .clone();
        let client_id = created["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted client id, got {created}"))
            .to_string();
        let expected_created = row.created.unwrap_or(DEFAULT_WINDOW_MINUTES);
        let answered = window_of(case, "CreateUserPoolClient", &created);
        assert_eq!(
            answered, expected_created,
            "case {case:?}: the create must report the window it stored \
             ({expected_created}), got {answered}"
        );

        for (step, (named, expected)) in row.updates.iter().copied().enumerate() {
            let updated = ok(
                case,
                &router,
                "UpdateUserPoolClient",
                &request_with_window(
                    &[("UserPoolId", &user_pool_id), ("ClientId", &client_id)],
                    named,
                ),
            )
            .await["UserPoolClient"]
                .clone();
            let answered = window_of(case, "UpdateUserPoolClient", &updated);
            assert_eq!(
                answered, expected,
                "case {case:?}: update {step} named {named:?}, so the answer must report \
                 window {expected}, got {answered}"
            );

            // The read-back: the answer is the STORED app client, so a
            // `DescribeUserPoolClient` of it reports the same window, and a
            // second read reports it again.
            let described = described_client(case, &router, &user_pool_id, &client_id).await;
            let read = window_of(case, "DescribeUserPoolClient", &described);
            assert_eq!(
                read, expected,
                "case {case:?}: the read after update {step} must report window \
                 {expected}, got {read}"
            );
            let again = described_client(case, &router, &user_pool_id, &client_id).await;
            let read_again = window_of(case, "the second DescribeUserPoolClient", &again);
            assert_eq!(
                read_again, expected,
                "case {case:?}: a second read after update {step} must report window \
                 {expected}, got {read_again}"
            );

            // The boundary of the rule: the same update named no
            // `RefreshTokenValidity`, and THAT member does go back to the value
            // every app client that configures none holds.
            let refresh = described.get("RefreshTokenValidity").and_then(Value::as_i64);
            assert_eq!(
                refresh,
                Some(DEFAULT_REFRESH_TOKEN_VALIDITY),
                "case {case:?}: update {step} named no RefreshTokenValidity, so the app \
                 client must hold {DEFAULT_REFRESH_TOKEN_VALIDITY}, got {refresh:?}"
            );
        }
    }
}
