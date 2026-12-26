// SPDX-License-Identifier: CC0-1.0

//! What refuses a registration a pre-sign-up function never evaluated: the pool's OWN rules,
//! on a pool that configures no such function at all.
//!
//! RULE under test: `LambdaConfigType$PreSignUp` names the function that "evaluates new users
//! and can bypass confirmation, link a federated user profile, or block sign-up requests"
//! (this service's model), and a pool that names none has every registration evaluated by
//! nobody — so the pool's own rules are what decide it: "the password must comply with the
//! password requirements of your user pool" (`SignUp.Password`) and a second user under a name
//! the pool already holds is refused `UsernameExistsException`, "thrown when Amazon Cognito
//! encounters a user name that already exists in the user pool" (this service's model).
//!
//! This is the other half of [`super::pre_sign_up_trigger`]'s ordering rule, which pins that a
//! function's verdict decides a registration AHEAD of these two: here nothing evaluates the
//! registration, so both still refuse exactly the registrations they always refused, and the
//! refused registration stores nobody. The rows differ along which rule the registration
//! breaks and along the sign-in namespace the pool holds its users in (a pool named by its own
//! usernames, and one whose users sign in with their email address, where the submitted value
//! is that address and the pool mints the name itself).

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A password satisfying a default pool's policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A password satisfying every requirement of that policy but its minimum length.
const TOO_SHORT_PASSWORD: &str = "Pw1!";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// One call of this service, addressed by `X-Amz-Target`.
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
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/us-east-1/cognito-idp/\
             aws4_request, SignedHeaders=host, Signature=not-verified",
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A call that must succeed, with its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The wire error code of a refusal body, without its namespace, and its message.
fn refusal(body: &Value) -> (String, String) {
    (
        body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        body["message"].as_str().unwrap_or_default().to_string(),
    )
}

/// Create a pool with `extra` merged into its configuration, and an app client of it.
async fn pool_with_client(
    router: &MultiServiceRouter,
    name: &str,
    extra: Value,
) -> (String, String) {
    let mut body = json!({
        "PoolName": name,
        "Schema": [{ "Name": "email", "AttributeDataType": "String" }],
    });
    if let Value::Object(members) = extra {
        for (member, value) in members {
            body[member] = value;
        }
    }
    let created = ok(router, "CreateUserPool", &body).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": format!("{name}-app") }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    (user_pool_id, client_id)
}

/// Which sign-in namespace the pool holds its users in.
#[derive(Debug, Clone, Copy)]
enum Namespace {
    /// Users are named by their own usernames.
    OwnUsername,
    /// "A user can use an email address … as a username when they sign up"
    /// (`UsernameAttributes`), so the submitted value is that address.
    EmailAddress,
}

/// RULE: on a pool that configures no pre-sign-up function, the pool's own password policy and
/// the names it already holds are what refuse a registration — and a refused registration
/// stores nobody.
#[tokio::test]
async fn a_registration_no_function_evaluated_is_refused_by_the_pools_own_rules() {
    let router = router();

    // (case, the namespace the pool names its users in, the password proposed, the expected
    //  error code and message, whether the registration reuses the name the pool holds)
    let rows: [(&str, Namespace, &str, &str, &str, bool); 6] = [
        (
            "a too-short password on a pool named by its own usernames",
            Namespace::OwnUsername,
            TOO_SHORT_PASSWORD,
            "InvalidPasswordException",
            "Password did not conform with policy: Password not long enough",
            false,
        ),
        (
            "a too-short password on a pool whose users sign in by email",
            Namespace::EmailAddress,
            TOO_SHORT_PASSWORD,
            "InvalidPasswordException",
            "Password did not conform with policy: Password not long enough",
            false,
        ),
        (
            "a name the pool already holds",
            Namespace::OwnUsername,
            GOOD_PASSWORD,
            "UsernameExistsException",
            "User already exists",
            true,
        ),
        (
            "an email address the pool already signs a user in by",
            Namespace::EmailAddress,
            GOOD_PASSWORD,
            "UsernameExistsException",
            "User already exists",
            true,
        ),
        (
            "a name the pool holds AND a too-short password",
            Namespace::OwnUsername,
            TOO_SHORT_PASSWORD,
            "InvalidPasswordException",
            "Password did not conform with policy: Password not long enough",
            true,
        ),
        (
            "the same, on a pool whose users sign in by email",
            Namespace::EmailAddress,
            TOO_SHORT_PASSWORD,
            "InvalidPasswordException",
            "Password did not conform with policy: Password not long enough",
            true,
        ),
    ];

    for (index, (case, namespace, password, expected_code, expected_message, reuses)) in
        rows.into_iter().enumerate()
    {
        let extra = match namespace {
            Namespace::OwnUsername => json!({}),
            Namespace::EmailAddress => json!({ "UsernameAttributes": ["email"] }),
        };
        let (user_pool_id, client_id) =
            pool_with_client(&router, &format!("no-trigger-{index}"), extra).await;
        // The registration the pool is to hold, which the rows that REUSE its name are judged
        // against. On a pool whose users sign in by email the submitted value IS the address,
        // so the name it is held under is the one the pool minted for it.
        let held = match namespace {
            Namespace::OwnUsername => "ada".to_string(),
            Namespace::EmailAddress => "ada@example.test".to_string(),
        };
        let first = ok(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": held,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [{ "Name": "email", "Value": "ada@example.test" }],
            }),
        )
        .await;
        let holder = first["UserSub"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the first registration must mint a sub"))
            .to_string();

        let username = match (reuses, namespace) {
            (true, _) => held.clone(),
            (false, Namespace::OwnUsername) => "grace".to_string(),
            (false, Namespace::EmailAddress) => "grace@example.test".to_string(),
        };
        let (status, answered) = call(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": username,
                "Password": password,
                "UserAttributes": [{ "Name": "email", "Value": "grace@example.test" }],
            }),
        )
        .await;
        let (code, message) = refusal(&answered);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, expected_code, expected_message),
            "case {case:?}: expected HTTP 400 {expected_code} {expected_message:?}, got {status} \
             ({answered})"
        );

        // The refused registration stored nobody: the pool holds exactly the one account it
        // held before, under the sub the first registration minted.
        let listed = ok(&router, "ListUsers", &json!({ "UserPoolId": user_pool_id })).await;
        let subs: Vec<String> = listed["Users"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|user| {
                user["Attributes"].as_array().and_then(|attributes| {
                    attributes
                        .iter()
                        .find(|attribute| attribute["Name"] == json!("sub"))
                        .and_then(|attribute| attribute["Value"].as_str())
                        .map(str::to_string)
                })
            })
            .collect();
        assert_eq!(
            subs,
            vec![holder.clone()],
            "case {case:?}: expected the pool to hold only the account it already held, got \
             {listed}"
        );
    }
}
