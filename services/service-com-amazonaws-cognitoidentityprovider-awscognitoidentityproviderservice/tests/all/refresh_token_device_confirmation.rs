// SPDX-License-Identifier: CC0-1.0

//! Whether a refresh token goes on renewing a session once the pool TRACKS the device
//! that session was issued to.
//!
//! RULE under test: a pool that remembers devices hands a sign-in from an unrecognized
//! device the key of the device it registered — "information that your user pool responds
//! with in `AuthenticationResult` when you configure it to remember devices and a user
//! signs in with an unrecognized device"
//! (`smithy_query(query="doc",shape="NewDeviceMetadataType")`) — and the session that
//! sign-in opened goes on being refreshable only while that device is one the pool holds
//! CONFIRMED for the user. A refresh presented for a session whose device was never
//! confirmed, or whose device has been forgotten since, is refused with HTTP 400,
//! `NotAuthorizedException` and the sentence `Invalid Refresh Token.`; the same token on a
//! pool that remembers no device carries no device condition and renews the session as any
//! other does.
//!
//! The rows span what the rule generalises over — whether the pool remembers devices at
//! all, and what has happened to the device the session was issued to — and each row is
//! asserted on BOTH operations that take a refresh token for a sign-in, because one token
//! cannot be refused on one surface and served on the other.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The endpoint host this suite's requests address.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A request's SigV4 credential scope is what routes it to this service. Nothing is
/// signed here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-target, Signature=0000";

/// The user every row signs in as, and the password it holds.
const USERNAME: &str = "ada";
const GOOD_PASSWORD: &str = "Chosen-Password-1!";

/// The wire error code and the sentence a refresh this pool does not authorize is refused
/// with ([`cognito_idp::state::UNAUTHORIZED_REFRESH_TOKEN`]).
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// This service alone: every row is served by its own operations.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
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
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// What has happened to the device the session was issued to by the time it is refreshed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Device {
    /// The pool remembers no device, so the sign-in registered none.
    Untracked,
    /// The pool registered a device for the sign-in and nothing confirmed it.
    Unconfirmed,
    /// `ConfirmDevice` registered it for the user.
    Confirmed,
    /// It was confirmed and then forgotten, so the pool holds it no more.
    Forgotten,
}

/// One row: the state of the session's device, and whether a refresh of that session is
/// served.
struct Row {
    case: &'static str,
    device: Device,
    /// Whether the refresh renews the session, or is refused as a token that does not
    /// authorize one.
    served: bool,
}

/// The rows: every state the device of a session can be in when it is refreshed.
const ROWS: &[Row] = &[
    Row {
        case: "a pool that remembers no device",
        device: Device::Untracked,
        served: true,
    },
    Row {
        case: "a session whose registered device nothing confirmed",
        device: Device::Unconfirmed,
        served: false,
    },
    Row {
        case: "a session whose device the user confirmed",
        device: Device::Confirmed,
        served: true,
    },
    Row {
        case: "a session whose confirmed device was forgotten again",
        device: Device::Forgotten,
        served: false,
    },
];

/// RULE: a session is refreshable while the device it was issued to is one the pool holds
/// confirmed, on every surface that takes its refresh token.
#[tokio::test]
async fn a_session_is_refreshable_while_its_device_is_confirmed() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router();
        let mut create = json!({ "PoolName": format!("refresh-device-pool-{index}") });
        if row.device != Device::Untracked {
            // "When you provide a value for any property of `DeviceConfiguration`, you
            // activate the device remembering for the user pool"
            // (`smithy_query(query="doc",shape="DeviceConfigurationType")`).
            create["DeviceConfiguration"] =
                json!({ "DeviceOnlyRememberedOnUserPrompt": false });
        }
        let created = ok(&router, case, "CreateUserPool", &create).await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        let client = ok(
            &router,
            case,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "refresh-device-client",
                "ExplicitAuthFlows": [
                    "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                    "ALLOW_USER_PASSWORD_AUTH",
                    "ALLOW_REFRESH_TOKEN_AUTH",
                ],
            }),
        )
        .await;
        let client_id = client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted client id, got {client}"))
            .to_string();
        ok(
            &router,
            case,
            "AdminCreateUser",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": USERNAME,
                "MessageAction": "SUPPRESS",
            }),
        )
        .await;
        ok(
            &router,
            case,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": USERNAME,
                "Password": GOOD_PASSWORD,
                "Permanent": true,
            }),
        )
        .await;

        // The sign-in whose session every row then refreshes.
        let signed_in = ok(
            &router,
            case,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
            }),
        )
        .await;
        let result = &signed_in["AuthenticationResult"];
        let refresh_token = result["RefreshToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the sign-in issues a refresh token, got {signed_in}"))
            .to_string();
        let access_token = result["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the sign-in issues an access token, got {signed_in}"))
            .to_string();
        let device_key = result["NewDeviceMetadata"]["DeviceKey"]
            .as_str()
            .map(str::to_string);
        assert_eq!(
            device_key.is_some(),
            row.device != Device::Untracked,
            "case {case:?}: a pool that remembers devices reports the one it registered, \
             got {signed_in}"
        );

        if matches!(row.device, Device::Confirmed | Device::Forgotten) {
            let device_key = device_key
                .as_deref()
                .unwrap_or_else(|| panic!("case {case:?}: the sign-in registered a device"));
            ok(
                &router,
                case,
                "ConfirmDevice",
                &json!({
                    "AccessToken": access_token,
                    "DeviceKey": device_key,
                    "DeviceName": "ada's phone",
                    // "A Secure Remote Password (SRP) value that your application
                    // generates when you register a user's device"
                    // (`smithy_query(query="shape",shape="DeviceSecretVerifierConfigType")`):
                    // base64 material, which this rule reads nothing of beyond its
                    // presence.
                    "DeviceSecretVerifierConfig": {
                        "PasswordVerifier": "ZGV2aWNlLXBhc3N3b3JkLXZlcmlmaWVy",
                        "Salt": "ZGV2aWNlLXNhbHQ",
                    },
                }),
            )
            .await;
            if row.device == Device::Forgotten {
                ok(
                    &router,
                    case,
                    "AdminForgetDevice",
                    &json!({
                        "UserPoolId": user_pool_id,
                        "Username": USERNAME,
                        "DeviceKey": device_key,
                    }),
                )
                .await;
            }
        }

        // Both surfaces that take a refresh token for a sign-in read the same state, so
        // each row is asserted on both.
        let surfaces = [
            (
                "AdminInitiateAuth",
                json!({
                    "UserPoolId": user_pool_id,
                    "ClientId": client_id,
                    "AuthFlow": "REFRESH_TOKEN_AUTH",
                    "AuthParameters": { "REFRESH_TOKEN": refresh_token },
                }),
            ),
            (
                "InitiateAuth",
                json!({
                    "ClientId": client_id,
                    "AuthFlow": "REFRESH_TOKEN_AUTH",
                    "AuthParameters": { "REFRESH_TOKEN": refresh_token },
                }),
            ),
        ];
        for (operation, body) in surfaces {
            let (status, payload) = call(&router, operation, &body).await;
            if row.served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: {operation} must renew the session, got {status} with \
                     {payload}"
                );
                let minted = payload["AuthenticationResult"]["AccessToken"].as_str();
                assert!(
                    minted.is_some_and(|token| !token.is_empty()),
                    "case {case:?}: {operation} must mint a new access token, got {payload}"
                );
            } else {
                assert_eq!(
                    (
                        status,
                        payload["__type"].as_str(),
                        payload["message"].as_str(),
                    ),
                    (
                        400,
                        Some(NOT_AUTHORIZED),
                        Some(cognito_idp::state::UNAUTHORIZED_REFRESH_TOKEN),
                    ),
                    "case {case:?}: {operation} must refuse the refresh of a session whose \
                     device the pool does not hold confirmed, got {status} with {payload}"
                );
            }
        }
    }
}

/// RULE, over a ROTATING app client: the device a session was issued to belongs to the
/// whole sign-in lineage, so the refresh token a rotation hands back carries it too — the
/// session it renews stops being refreshable the moment the pool stops holding that device
/// confirmed, exactly as the token the sign-in itself issued does.
#[tokio::test]
async fn a_rotated_refresh_token_keeps_the_sessions_device() {
    let case = "a rotating app client on a pool that remembers devices";
    let router = router();
    let created = ok(
        &router,
        case,
        "CreateUserPool",
        &json!({
            "PoolName": "refresh-device-rotation-pool",
            "DeviceConfiguration": { "DeviceOnlyRememberedOnUserPrompt": false },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
        .to_string();
    let client = ok(
        &router,
        case,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "rotating-client",
            // A rotating client renews a session through `GetTokensFromRefreshToken`, the
            // operation that rotates one, so it lists no refresh-token sign-in flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
            // "When enabled, your app client issues new ID, access, and refresh tokens when
            // users renew their sessions with refresh tokens"
            // (`smithy_query(query="shape",shape="RefreshTokenRotationType")`).
            "RefreshTokenRotation": { "Feature": "ENABLED", "RetryGracePeriodSeconds": 0 },
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a minted client id, got {client}"))
        .to_string();
    ok(
        &router,
        case,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        &router,
        case,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    let signed_in = ok(
        &router,
        case,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let result = &signed_in["AuthenticationResult"];
    let refresh_token = result["RefreshToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in issues a refresh token, got {signed_in}"))
        .to_string();
    let access_token = result["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in issues an access token, got {signed_in}"))
        .to_string();
    let device_key = result["NewDeviceMetadata"]["DeviceKey"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in registers a device, got {signed_in}"))
        .to_string();
    ok(
        &router,
        case,
        "ConfirmDevice",
        &json!({
            "AccessToken": access_token,
            "DeviceKey": device_key,
            "DeviceName": "ada's phone",
            "DeviceSecretVerifierConfig": {
                "PasswordVerifier": "ZGV2aWNlLXBhc3N3b3JkLXZlcmlmaWVy",
                "Salt": "ZGV2aWNlLXNhbHQ",
            },
        }),
    )
    .await;

    // The rotation: the confirmed device's session renews, and the caller is handed a
    // REPLACEMENT refresh token.
    let rotated = ok(
        &router,
        case,
        "GetTokensFromRefreshToken",
        // "You must provide the confirmed device key in this request if device remembering
        // is enabled in your user pool"
        // (`smithy_query(query="operation",operation="GetTokensFromRefreshToken")`).
        &json!({
            "ClientId": client_id,
            "RefreshToken": refresh_token,
            "DeviceKey": device_key,
        }),
    )
    .await;
    let rotated_token = rotated["AuthenticationResult"]["RefreshToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a rotation hands back a refresh token, got {rotated}"))
        .to_string();
    assert_ne!(
        rotated_token, refresh_token,
        "case {case:?}: a rotating client replaces the submitted refresh token"
    );

    // The pool stops holding the device, and the ROTATED token stops renewing the session.
    ok(
        &router,
        case,
        "AdminForgetDevice",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "DeviceKey": device_key,
        }),
    )
    .await;
    let (status, payload) = call(
        &router,
        "GetTokensFromRefreshToken",
        &json!({
            "ClientId": client_id,
            "RefreshToken": rotated_token,
            "DeviceKey": device_key,
        }),
    )
    .await;
    assert_eq!(
        (
            status,
            payload["__type"].as_str(),
            payload["message"].as_str(),
        ),
        (
            400,
            Some(NOT_AUTHORIZED),
            Some(cognito_idp::state::UNAUTHORIZED_REFRESH_TOKEN),
        ),
        "case {case:?}: the rotated token must carry the session's device, so a forgotten \
         device ends it, got {status} with {payload}"
    );
}
