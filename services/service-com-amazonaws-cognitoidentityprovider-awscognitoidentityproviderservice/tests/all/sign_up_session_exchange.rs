// SPDX-License-Identifier: CC0-1.0

//! The session a self-service registration hands out, over the wire, driven through the
//! router exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a registration that leaves an account owing its confirmation
//! starts a session for that exchange and answers with it — "a session Id that you can pass
//! to `ConfirmSignUp` when you want to immediately sign in your user with the `USER_AUTH`
//! flow after they complete sign-up"
//! (`smithy_query(query="doc",shape="SignUpResponse",member="Session")`) — and the
//! confirmation that presents one of that registration's own sessions continues it and
//! answers with "a session identifier that you can use to immediately sign in the confirmed
//! user" (`ConfirmSignUpResponse.Session`).** A registration that confirmed the account
//! itself leaves no confirmation to answer and so starts no session; a confirmation that
//! presents a value which is no outstanding session of the NAMED user's own registration
//! through that app client is refused `CodeMismatchException` and leaves the account
//! owing its confirmation, because a registration session is an authentication artifact
//! bound to one user of one app client; and a confirmation presenting NO session confirms
//! the account and offers no immediate sign-in.
//!
//! The session is a real stored one, bounded by the app client's own `AuthSessionValidity`
//! like every other session of this service, and `SessionType` is `@length` 20..4096
//! (`smithy_query(query="shape",shape="SessionType")`), which every answered value is
//! asserted against. The rows span what the rule generalises over: a pool that verifies an
//! attribute and one that verifies none, an app client configured for choice-based sign-in
//! and one that is not, two registrations of one app client, and a confirmation presenting
//! another user's registration session, the same user's session of another app client, a
//! value this service never issued, or none at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use cognito_idp::state;

/// A request's SigV4 credential scope is what routes it to this service. The signature is
/// never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// `SessionType`'s modelled length window.
const SESSION_MINIMUM: usize = 20;
const SESSION_MAXIMUM: usize = 4096;

/// The emulator under test and the engine its state is reached through.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

/// One emulator with just this service mounted.
fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    Emulator { engine, router }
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
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// A pool and an app client for a row: `auto_verified` is the pool's
/// `AutoVerifiedAttributes` (left unset when empty) and `flows` the client's
/// `ExplicitAuthFlows`.
async fn pool_and_client(
    router: &MultiServiceRouter,
    case: &str,
    auto_verified: &[&str],
    flows: &[&str],
) -> (String, String) {
    let mut pool_request = json!({
        "PoolName": "sign-up-session-pool",
        // `ALLOW_USER_AUTH` documents "the Essentials tier or higher"
        // (`UserPoolClientType.ExplicitAuthFlows`), so every row's pool is on that plan.
        "UserPoolTier": "ESSENTIALS",
    });
    if let Some(target) = pool_request.as_object_mut() {
        if !auto_verified.is_empty() {
            target.insert(
                "AutoVerifiedAttributes".to_string(),
                json!(auto_verified),
            );
        }
    }
    let created = ok(router, "CreateUserPool", &pool_request).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a minted pool id: {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "sign-up-session-client",
            "ExplicitAuthFlows": flows,
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a minted client id: {client}"))
        .to_string();
    (user_pool_id, client_id)
}

/// Register `username` through `client_id` and return the whole answer.
async fn sign_up(router: &MultiServiceRouter, client_id: &str, username: &str) -> Value {
    ok(
        router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": format!("{username}@example.com") }],
        }),
    )
    .await
}

/// The confirmation code the registration of `username` issued, read off the stored user —
/// the code travels to the registrant, so this suite reads it from state rather than
/// computing one.
fn outstanding_code(
    engine: &Arc<engine::InMemoryEngine>,
    user_pool_id: &str,
    username: &str,
) -> String {
    let service_state = state::service_state(&**engine).expect("this service's state");
    let mut guard = service_state.lock();
    guard
        .pool_mut(user_pool_id)
        .and_then(|pool| pool.user_mut(username))
        .and_then(|user| {
            user.outstanding_codes
                .get(&state::CodePurpose::SignUpConfirmation)
        })
        .map(|code| code.code.clone())
        .expect("the registration issued a confirmation code")
}

/// Assert `session` is a value `SessionType` admits.
fn assert_session_shape(case: &str, session: &Value) {
    let token = session
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry a session, got {session}"));
    let length = token.chars().count();
    assert!(
        (SESSION_MINIMUM..=SESSION_MAXIMUM).contains(&length),
        "case {case:?}: a session is {SESSION_MINIMUM}..{SESSION_MAXIMUM} characters, \
         got {length} in {token:?}"
    );
}

#[tokio::test]
async fn a_registration_that_owes_a_confirmation_hands_out_a_session() {
    let instance = emulator();
    // The rows differ along what the pool verifies — so along whether the registration
    // delivered a code at all — and along the flows the app client is configured for: the
    // session belongs to the registration, not to one app client's configuration.
    let rows: [(&str, &[&str], &[&str]); 3] = [
        (
            "a pool that verifies the email, through a choice-based sign-in client",
            &["email"],
            &["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        ),
        (
            "a pool that verifies nothing, through the same client",
            &[],
            &["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        ),
        (
            "a client configured for no choice-based sign-in",
            &["email"],
            &["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        ),
    ];
    for (case, auto_verified, flows) in rows {
        let (_, client_id) =
            pool_and_client(&instance.router, case, auto_verified, flows).await;
        let registered = sign_up(&instance.router, &client_id, "grace.hopper").await;
        assert_eq!(
            registered["UserConfirmed"],
            json!(false),
            "case {case:?}: the account must owe its confirmation, got {registered}"
        );
        assert_session_shape(case, &registered["Session"]);
    }
}

#[tokio::test]
async fn two_registrations_of_one_client_get_sessions_of_their_own() {
    let instance = emulator();
    let case = "two registrations of one app client";
    let (_, client_id) = pool_and_client(
        &instance.router,
        case,
        &["email"],
        &["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
    )
    .await;
    let first = sign_up(&instance.router, &client_id, "ada.lovelace").await["Session"].clone();
    let second = sign_up(&instance.router, &client_id, "grace.hopper").await["Session"].clone();
    assert_session_shape(case, &first);
    assert_session_shape(case, &second);
    assert_ne!(
        first, second,
        "case {case:?}: each registration starts its own session, got {first} twice"
    );
}

#[tokio::test]
async fn a_confirmation_continues_the_session_its_own_registration_handed_out() {
    let instance = emulator();
    let case = "the registration's own session";
    let (user_pool_id, client_id) = pool_and_client(
        &instance.router,
        case,
        &["email"],
        &["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
    )
    .await;
    let username = "ada.lovelace";
    let registered = sign_up(&instance.router, &client_id, username).await;
    let session = registered["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the registration carries a session"))
        .to_string();
    let code = outstanding_code(&instance.engine, &user_pool_id, username);

    let confirmed = ok(
        &instance.router,
        "ConfirmSignUp",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "ConfirmationCode": code,
            "Session": session,
        }),
    )
    .await;
    assert_eq!(
        confirmed["Session"],
        json!(session),
        "case {case:?}: the confirmation continues the session it was handed, got {confirmed}"
    );
    // The account really is confirmed, so the session is the one an immediate sign-in of a
    // confirmed user would continue from.
    let read = ok(
        &instance.router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    assert_eq!(
        read["UserStatus"],
        json!("CONFIRMED"),
        "case {case:?}: the confirmation confirms the account, got {read}"
    );
}

#[tokio::test]
async fn a_confirmation_presenting_a_session_of_another_exchange_is_refused_and_confirms_nothing() {
    let instance = emulator();
    // The rows differ along WHICH value the confirmation presents: another user's
    // registration session on the same app client, the same user's registration session
    // on ANOTHER app client, a value this service never issued, and no session at all.
    // Each of the first three states an authentication state this confirmation is not
    // part of and is refused with the account left owing its confirmation; the last
    // presents no session, so the code confirms the account and no immediate sign-in is
    // offered.
    let case = "a session of another exchange";
    let (user_pool_id, client_id) = pool_and_client(
        &instance.router,
        case,
        &["email"],
        &["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
    )
    .await;
    // A second app client of the SAME pool, so one row presents a session of the named
    // user's registration through a client this request is not made through.
    let second = ok(
        &instance.router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "sign-up-session-second-client",
            "ExplicitAuthFlows": ["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a minted client id"))
        .to_string();
    let other = sign_up(&instance.router, &client_id, "grace.hopper").await["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the other registration carries a session"))
        .to_string();

    /// What a confirmation presenting a session of another exchange is refused with:
    /// `CodeMismatchException` carrying the fixed sentence this service words an
    /// authentication state a request is not part of with. The STATUS is the one this
    /// `awsJson1_1` endpoint carries for every refusal, whatever `@httpError` the model
    /// annotates the shape with (`error_wire.rs`).
    const REFUSED: (u16, &str, &str) = (
        400,
        "CodeMismatchException",
        "Invalid code or auth state for the user.",
    );

    /// Which app client a row's registration is made through, which is also the client
    /// the session it presents was minted for.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum RegisteredThrough {
        /// The app client the confirmation is made through.
        ThisClient,
        /// A second app client of the same pool, so the session the confirmation
        /// presents was minted for a client this request is not made through.
        AnotherClient,
    }

    let rows: [(&str, &str, RegisteredThrough, Option<String>); 4] = [
        (
            "another user's registration session",
            "ada.lovelace",
            RegisteredThrough::ThisClient,
            Some(other),
        ),
        (
            "a value this service never issued",
            "alan.turing",
            RegisteredThrough::ThisClient,
            Some("session-this-service-never-issued".to_string()),
        ),
        (
            "this user's session of another app client",
            "grete.hermann",
            RegisteredThrough::AnotherClient,
            None,
        ),
        (
            "no session at all",
            "katherine.johnson",
            RegisteredThrough::ThisClient,
            None,
        ),
    ];
    for (label, username, registered_through, presented) in rows {
        // One registration per row, through the app client the row names: a user of a
        // pool is registered once, so the session it presents is the one that
        // registration handed out.
        let registering_client = match registered_through {
            RegisteredThrough::ThisClient => &client_id,
            RegisteredThrough::AnotherClient => &second,
        };
        let registered = sign_up(&instance.router, registering_client, username).await;
        let presented = match presented {
            Some(presented) => Some(presented),
            None if registered_through == RegisteredThrough::AnotherClient => {
                Some(registered["Session"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {label:?}: that registration's session"))
                    .to_string())
            }
            None => None,
        };
        let code = outstanding_code(&instance.engine, &user_pool_id, username);
        let mut body = json!({
            "ClientId": client_id,
            "Username": username,
            "ConfirmationCode": code,
        });
        if let (Some(target), Some(session)) = (body.as_object_mut(), presented.as_ref()) {
            target.insert("Session".to_string(), json!(session));
        }
        let (status, payload) = call(&instance.router, "ConfirmSignUp", &body).await;
        if presented.is_some() {
            let answered = (
                status,
                payload
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or("<no __type>"),
                payload
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("<no message>"),
            );
            assert_eq!(
                answered, REFUSED,
                "case {label:?}: a session of another exchange must be refused, got \
                 {status} with {payload}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {label:?}: a confirmation presenting no session is served, got \
                 {status} with {payload}"
            );
            assert_eq!(
                payload["Session"],
                Value::Null,
                "case {label:?}: no immediate sign-in is offered, got {payload}"
            );
        }
        // The account is confirmed exactly where the confirmation was served: a refused
        // one leaves the registration owing its confirmation.
        let expected_status = if presented.is_some() {
            "UNCONFIRMED"
        } else {
            "CONFIRMED"
        };
        let read = ok(
            &instance.router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
        assert_eq!(
            read["UserStatus"],
            json!(expected_status),
            "case {label:?}: expected the account {expected_status}, got {read}"
        );
        // A refusal spends neither the code nor the registration: the same code still
        // confirms the account once the request presents no foreign session.
        if presented.is_some() {
            let confirmed = ok(
                &instance.router,
                "ConfirmSignUp",
                &json!({
                    "ClientId": client_id,
                    "Username": username,
                    "ConfirmationCode": code,
                }),
            )
            .await;
            assert_eq!(
                confirmed["Session"],
                Value::Null,
                "case {label:?}: the retry presents no session, got {confirmed}"
            );
        }
    }
}

/// Register `username` through `client_id`, confirm it with its own code and its own
/// registration session, and return the session the confirmation answered with — the
/// one "you can use to immediately sign in the confirmed user"
/// (`ConfirmSignUpResponse.Session`).
async fn registered_and_confirmed(
    instance: &Emulator,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
) -> String {
    let session = sign_up(&instance.router, client_id, username).await["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the registration of {username:?} carries a session"))
        .to_string();
    let code = outstanding_code(&instance.engine, user_pool_id, username);
    let confirmed = ok(
        &instance.router,
        "ConfirmSignUp",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "ConfirmationCode": code,
            "Session": session,
        }),
    )
    .await;
    confirmed["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the confirmation of {username:?} answers a session"))
        .to_string()
}

/// Start a choice-based sign-in of `username`, presenting `session` where one is given.
async fn user_auth_sign_in(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    session: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({
        "ClientId": client_id,
        "AuthFlow": "USER_AUTH",
        "AuthParameters": { "USERNAME": username },
    });
    if let (Some(target), Some(session)) = (body.as_object_mut(), session) {
        target.insert("Session".to_string(), json!(session));
    }
    call(router, "InitiateAuth", &body).await
}

#[tokio::test]
async fn the_confirmation_session_signs_its_own_user_in_once_and_no_one_else() {
    let instance = emulator();
    let case = "a sign-in on a confirmation session";
    let (user_pool_id, client_id) = pool_and_client(
        &instance.router,
        case,
        &["email"],
        &["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
    )
    .await;
    // Two confirmed users of one app client, each holding the session its OWN
    // confirmation answered with, and one registration left UNCONFIRMED, whose session is
    // still waiting on the confirmation rather than on a sign-in.
    let ada = registered_and_confirmed(&instance, &user_pool_id, &client_id, "ada.lovelace").await;
    let grace =
        registered_and_confirmed(&instance, &user_pool_id, &client_id, "grace.hopper").await;
    let unconfirmed = sign_up(&instance.router, &client_id, "alan.turing").await["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: that registration carries a session"))
        .to_string();

    /// What a sign-in presenting a session of another exchange is refused with: the
    /// fixed sentence this service words an authentication state a request is not part
    /// of with, under the modelled `NotAuthorizedException`. The STATUS is the one this
    /// `awsJson1_1` endpoint carries for every refusal, whatever `@httpError` the model
    /// annotates the shape with (`error_wire.rs`).
    const NOT_THIS_USERS: (u16, &str, &str) = (
        400,
        "NotAuthorizedException",
        "Invalid code or auth state for the user.",
    );

    // The rows differ along WHICH session the sign-in presents for `ada.lovelace`:
    // another confirmed user's session, a registration session still waiting on its own
    // confirmation, and a value this service never issued. Each is refused the same way,
    // and none of them spends Ada's own session — which the sign-in after them uses.
    let rows: [(&str, &str); 3] = [
        ("another user's confirmation session", grace.as_str()),
        ("a session still owing its confirmation", unconfirmed.as_str()),
        (
            "a value this service never issued",
            "session-this-service-never-issued",
        ),
    ];
    for (label, presented) in rows {
        let (status, payload) =
            user_auth_sign_in(&instance.router, &client_id, "ada.lovelace", Some(presented)).await;
        let answered = (
            status,
            payload
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or("<no __type>"),
            payload
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("<no message>"),
        );
        assert_eq!(
            answered, NOT_THIS_USERS,
            "case {label:?}: a sign-in on a session of another exchange must be refused, \
             got {status} with {payload}"
        );
    }

    // Ada's OWN confirmation session IS the first factor: the sign-in completes in this
    // call, with the tokens and no challenge at all.
    let (status, signed_in) =
        user_auth_sign_in(&instance.router, &client_id, "ada.lovelace", Some(&ada)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user's own confirmation session signs it in, got {status} with \
         {signed_in}"
    );
    assert_eq!(
        signed_in["ChallengeName"],
        Value::Null,
        "case {case:?}: the confirmation code counts as the first factor, so no challenge \
         is served, got {signed_in}"
    );
    for member in ["AccessToken", "IdToken", "RefreshToken"] {
        let token = signed_in["AuthenticationResult"][member].as_str();
        assert!(
            token.is_some_and(|token| !token.is_empty()),
            "case {case:?}: the sign-in must answer a {member}, got {signed_in}"
        );
    }

    // A sign-in completes on such a session ONCE: replaying it is refused as the spent
    // session it is, and so is a second sign-in of the same user on it.
    const ALREADY_USED: (u16, &str, &str) = (
        400,
        "NotAuthorizedException",
        "Invalid session for the user, session can only be used once.",
    );
    for attempt in 1..=2 {
        let (status, payload) =
            user_auth_sign_in(&instance.router, &client_id, "ada.lovelace", Some(&ada)).await;
        let answered = (
            status,
            payload
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or("<no __type>"),
            payload
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("<no message>"),
        );
        assert_eq!(
            answered, ALREADY_USED,
            "case replay {attempt} of a spent confirmation session: expected the one-use \
             refusal, got {status} with {payload}"
        );
    }

    // The other user's own session is untouched by any of it, so it still signs that user
    // in — the control that keeps the refusals above about the session's binding rather
    // than about the operation refusing every session.
    let (status, signed_in) =
        user_auth_sign_in(&instance.router, &client_id, "grace.hopper", Some(&grace)).await;
    assert_eq!(
        (status, signed_in["ChallengeName"].clone()),
        (200, Value::Null),
        "case {case:?}: the second user's own session still signs it in, got {status} with \
         {signed_in}"
    );
    assert!(
        signed_in["AuthenticationResult"]["IdToken"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "case {case:?}: that sign-in must answer its tokens, got {signed_in}"
    );

    // And a sign-in that presents NO session is the choice-based entry point it always
    // was: the caller is offered the factors this user can present.
    let (status, offered) =
        user_auth_sign_in(&instance.router, &client_id, "grace.hopper", None).await;
    assert_eq!(
        (status, offered["ChallengeName"].clone()),
        (200, json!("SELECT_CHALLENGE")),
        "case {case:?}: a sign-in presenting no session serves the choice, got {status} with \
         {offered}"
    );
}
