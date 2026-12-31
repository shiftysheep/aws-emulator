// SPDX-License-Identifier: CC0-1.0

//! The PER-USER HOURLY request caps a user pool holds its self-service
//! operations to, over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: each capped operation serves ONE user a published number of requests per
//! hour, and the request past that number is refused 400
//! `LimitExceededException` — "this exception is thrown when a user exceeds the
//! limit for a requested Amazon Web Services resource"
//! (`smithy_query(query="operation",operation="ChangePassword,ConfirmSignUp,ResendConfirmationCode")`,
//! each of which declares it) — with the fixed sentence
//! [`ATTEMPT_LIMIT_EXCEEDED`]. The cap belongs to the USER the call was made
//! for, so another user of the same pool is served while one user is capped, and
//! the capped request changes nothing: the user keeps its password, its status
//! and its outstanding code.
//!
//! A call counts whatever it was ANSWERED, which the confirmation rows below show
//! by spending the cap on requests the pool refuses for the account's own state.
//!
//! The rows span what the rule generalises over, so no row is the rule: the
//! OPERATION capped (the password change, the confirmation and the
//! confirmation-code resend, which is every capped operation), the CAP each one
//! carries (five and fifteen), the ANSWER the requests under the cap were given
//! (served, and refused for the account's state), and the USER the request was
//! made for (the capped one and another of the same pool).
//!
//! The window itself — a request stops counting an hour after it was made — is
//! the pure rule of `src/state/hourly_attempts.rs`, asserted there against a
//! clock this suite cannot move.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The sentence every capped request is refused with.
const ATTEMPT_LIMIT_EXCEEDED: &str = "Attempt limit exceeded, please try after some time.";

/// The error class a capped request is refused with.
const LIMIT_EXCEEDED: &str = "LimitExceededException";

/// How many `ChangePassword` requests one user is served in an hour, and how many
/// `ResendConfirmationCode` requests: Amazon Cognito's published per-user hourly
/// quota for each of them.
const CREDENTIAL_CAP: usize = 5;

/// How many `ConfirmSignUp` requests one user is served in an hour: Amazon
/// Cognito's published per-user hourly quota for it, three times the quota of the
/// operations that act on a credential or send a message.
const CONFIRMATION_CAP: usize = 15;

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// Assert that `payload` is the capped refusal, naming `case`.
fn refused_as_capped(case: &str, status: u16, payload: &Value) {
    assert_eq!(
        (status, error_code(payload), error_message(payload)),
        (REFUSED, LIMIT_EXCEEDED, ATTEMPT_LIMIT_EXCEEDED),
        "case {case:?}: expected the capped refusal, got {status} with {payload}"
    );
}

/// A pool with one app client that allows the password sign-in these rows read a
/// stored password back through. Answers `(UserPoolId, ClientId)`.
async fn pool_with_client(router: &MultiServiceRouter, name: &str, members: &Value) -> (String, String) {
    let mut body = json!({ "PoolName": name });
    if let Some(extra) = members.as_object() {
        for (member, value) in extra {
            body[member] = value.clone();
        }
    }
    let created = ok(router, "CreateUserPool", &body).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    (user_pool_id, client_id)
}

/// Create `username` in `user_pool_id` holding `password` permanently, sign it in
/// and answer its access token.
async fn signed_in_user(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
    password: &str,
) -> String {
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": password,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": password },
        }),
    )
    .await;
    signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .expect("a minted access token")
        .to_string()
}

/// The status of `username` as `AdminGetUser` reports it.
async fn user_status(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserStatus"]
        .as_str()
        .expect("a reported user status")
        .to_string()
}

/// The password `index` of a run of changes, each inside the pool's default
/// policy and each different from the ones before it.
fn password(index: usize) -> String {
    format!("Str0ng-Passw0rd-{index}!")
}

#[tokio::test]
async fn the_password_changes_one_user_is_served_in_an_hour_are_capped() {
    let router = router();
    let (user_pool_id, client_id) = pool_with_client(&router, "hourly-change", &json!({})).await;
    let first = password(0);
    let capped_token = signed_in_user(&router, &user_pool_id, &client_id, "ada", &first).await;
    let other_token = signed_in_user(&router, &user_pool_id, &client_id, "bob", &first).await;

    // Every request up to the cap is served, so the refusal below is about the
    // cap and not about the password each request proposed.
    let mut held = first.clone();
    for request in 1..=CREDENTIAL_CAP {
        let proposed = password(request);
        let answered = call(
            &router,
            "ChangePassword",
            &json!({
                "AccessToken": &capped_token,
                "PreviousPassword": &held,
                "ProposedPassword": &proposed,
            }),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case \"request {request} of {CREDENTIAL_CAP}\": must be served, got {} with {}",
            answered.status, answered.payload
        );
        held = proposed;
    }

    // One past the cap, and the next one too: the refusal is the state of the
    // user rather than a judgement of this request.
    for request in [CREDENTIAL_CAP + 1, CREDENTIAL_CAP + 2] {
        let case = format!("request {request}, past the cap of {CREDENTIAL_CAP}");
        let proposed = password(request);
        let answered = call(
            &router,
            "ChangePassword",
            &json!({
                "AccessToken": &capped_token,
                "PreviousPassword": &held,
                "ProposedPassword": &proposed,
            }),
        )
        .await;
        refused_as_capped(&case, answered.status, &answered.payload);
    }

    // The capped user's own state is untouched: it still signs in with the
    // password its last served change stored, and it is still confirmed.
    let signed_in = call(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": &client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": "ada", "PASSWORD": &held },
        }),
    )
    .await;
    assert_eq!(
        signed_in.status, 200,
        "case \"the capped user\": its stored password must still sign it in, got {} with {}",
        signed_in.status, signed_in.payload
    );
    let status = user_status(&router, &user_pool_id, "ada").await;
    assert_eq!(
        status, "CONFIRMED",
        "case \"the capped user\": its status must be unchanged, got {status:?}"
    );

    // Another user of the SAME pool is served: the cap belongs to the user.
    let answered = call(
        &router,
        "ChangePassword",
        &json!({
            "AccessToken": &other_token,
            "PreviousPassword": &first,
            "ProposedPassword": password(99),
        }),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case \"another user of the same pool\": must be served, got {} with {}",
        answered.status, answered.payload
    );
}

#[tokio::test]
async fn the_confirmation_code_resends_one_user_is_served_in_an_hour_are_capped() {
    let router = router();
    let (user_pool_id, client_id) = pool_with_client(
        &router,
        "hourly-resend",
        &json!({ "AutoVerifiedAttributes": ["email"] }),
    )
    .await;

    // Two registrations waiting on their confirmation code, so one can be capped
    // while the other is still served.
    for username in ["ada", "bob"] {
        ok(
            &router,
            "SignUp",
            &json!({
                "ClientId": &client_id,
                "Username": username,
                "Password": password(0),
                "UserAttributes": [{ "Name": "email", "Value": format!("{username}@example.com") }],
            }),
        )
        .await;
    }

    let resend = |username: &'static str| {
        let router = &router;
        let client_id = client_id.clone();
        async move {
            call(
                router,
                "ResendConfirmationCode",
                &json!({ "ClientId": client_id, "Username": username }),
            )
            .await
        }
    };

    for request in 1..=CREDENTIAL_CAP {
        let answered = resend("ada").await;
        assert_eq!(
            answered.status, 200,
            "case \"resend {request} of {CREDENTIAL_CAP}\": must be served, got {} with {}",
            answered.status, answered.payload
        );
        assert_eq!(
            answered.payload["CodeDeliveryDetails"]["DeliveryMedium"],
            json!("EMAIL"),
            "case \"resend {request} of {CREDENTIAL_CAP}\": the code goes out by email, got {}",
            answered.payload
        );
    }
    for request in [CREDENTIAL_CAP + 1, CREDENTIAL_CAP + 2] {
        let case = format!("resend {request}, past the cap of {CREDENTIAL_CAP}");
        let answered = resend("ada").await;
        refused_as_capped(&case, answered.status, &answered.payload);
    }

    // The capped registration is untouched: it is still waiting on its
    // confirmation.
    let status = user_status(&router, &user_pool_id, "ada").await;
    assert_eq!(
        status, "UNCONFIRMED",
        "case \"the capped user\": its registration must be unchanged, got {status:?}"
    );

    // The other registration of the same pool is still served.
    let answered = resend("bob").await;
    assert_eq!(
        answered.status, 200,
        "case \"another user of the same pool\": must be served, got {} with {}",
        answered.status, answered.payload
    );
}

#[tokio::test]
async fn the_confirmations_one_user_is_served_in_an_hour_are_capped() {
    let router = router();
    let (user_pool_id, client_id) = pool_with_client(
        &router,
        "hourly-confirm",
        &json!({ "AutoVerifiedAttributes": ["email"] }),
    )
    .await;
    for username in ["ada", "bob"] {
        ok(
            &router,
            "SignUp",
            &json!({
                "ClientId": &client_id,
                "Username": username,
                "Password": password(0),
                "UserAttributes": [{ "Name": "email", "Value": format!("{username}@example.com") }],
            }),
        )
        .await;
        // Confirmed administratively, so every request below is answered by the
        // account's own state rather than by the code it carried — which is what
        // shows a request counts against the cap whatever it was answered.
        ok(
            &router,
            "AdminConfirmSignUp",
            &json!({ "UserPoolId": &user_pool_id, "Username": username }),
        )
        .await;
    }

    let confirm = |username: &'static str| {
        let router = &router;
        let client_id = client_id.clone();
        async move {
            call(
                router,
                "ConfirmSignUp",
                &json!({
                    "ClientId": client_id,
                    "Username": username,
                    "ConfirmationCode": "123456",
                }),
            )
            .await
        }
    };

    // The requests under the cap are answered on their own merits: the account is
    // already confirmed, so each one is refused for that and not for the cap.
    for request in 1..=CONFIRMATION_CAP {
        let answered = confirm("ada").await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                error_message(&answered.payload)
            ),
            (
                REFUSED,
                "NotAuthorizedException",
                "User cannot be confirmed. Current status is CONFIRMED"
            ),
            "case \"confirmation {request} of {CONFIRMATION_CAP}\": expected the account's own \
             state, got {} with {}",
            answered.status,
            answered.payload
        );
    }
    for request in [CONFIRMATION_CAP + 1, CONFIRMATION_CAP + 2] {
        let case = format!("confirmation {request}, past the cap of {CONFIRMATION_CAP}");
        let answered = confirm("ada").await;
        refused_as_capped(&case, answered.status, &answered.payload);
    }

    // The capped user's own state is untouched, and another user of the same pool
    // is still answered on its own merits.
    let status = user_status(&router, &user_pool_id, "ada").await;
    assert_eq!(
        status, "CONFIRMED",
        "case \"the capped user\": its status must be unchanged, got {status:?}"
    );
    let answered = confirm("bob").await;
    assert_eq!(
        (answered.status, error_code(&answered.payload)),
        (REFUSED, "NotAuthorizedException"),
        "case \"another user of the same pool\": must be answered on its own merits, got {} with \
         {}",
        answered.status,
        answered.payload
    );
}
