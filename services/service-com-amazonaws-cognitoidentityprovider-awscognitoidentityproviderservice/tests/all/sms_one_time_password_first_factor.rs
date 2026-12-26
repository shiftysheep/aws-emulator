// SPDX-License-Identifier: CC0-1.0

//! The text-message one-time password as a FIRST authentication factor of the
//! choice-based (`USER_AUTH`) sign-in, driven over the wire through the router
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `SMS_OTP` is one of the factors a choice-based sign-in
//! may START with — "for `SMS_OTP` and `EMAIL_OTP`, respond with the username and
//! answer. Your user pool will send a code for the user to submit in the next
//! challenge response"
//! (`smithy_query(query="doc",shape="RespondToAuthChallengeRequest",member="ChallengeResponses")`)
//! — so naming it SENDS an eight-digit one-time password to the user's verified
//! phone number and serves the `SMS_OTP` challenge, reporting the medium it
//! travelled over and the masked number it went to. That challenge is answered
//! with the delivered code in `SMS_OTP_CODE`
//! (`"ChallengeName": "SMS_OTP", "ChallengeResponses": {"SMS_OTP_CODE": "[code]",
//! "USERNAME": "[username]"}`, the same doc): the right code completes the
//! sign-in with tokens, a wrong one is refused `400 CodeMismatchException` and
//! leaves the challenge standing, and a user holding no verified number is
//! refused as the destination it has none of.
//!
//! The rows differ along what the rule generalises over: WHICH call names the
//! factor — `InitiateAuth` naming it as its `PREFERRED_CHALLENGE`, and the
//! `SELECT_CHALLENGE` response naming it as its `ANSWER` — since both doors serve
//! the one challenge. Every assertion names its case and reports the value the
//! call answered.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The IAM role a pool publishes its text messages as
/// (`SmsConfigurationType.SnsCallerArn`), which a pool allowing the text-message
/// factor has to name.
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// The number the user holds, verified, so a code really can be texted to it.
const PHONE_NUMBER: &str = "+15550100042";

/// How many digits the one-time password of a sign-in challenge carries.
const SIGN_IN_CODE_DIGITS: usize = 8;

/// The status every refusal below carries.
const REFUSED: u16 = 400;

/// The sentence a presented code that is not the delivered one earns.
const INVALID_AUTH_STATE: &str = "Invalid code or auth state for the user.";

/// One emulator with just this service mounted, beside the engine holding its
/// state — the delivered code is read out of it, because no response carries one.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// Call `operation` with `body`, and return its status and JSON body.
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

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The one-time password a challenge session delivered, read out of the
/// emulator's own state because nothing in the response carries it.
fn session_code(engine: &Arc<engine::InMemoryEngine>, session: &str) -> String {
    let service_state = state::service_state(&**engine).expect("this service's state");
    let guard = service_state.lock();
    guard
        .auth_sessions
        .get(session)
        .and_then(|stored| stored.code.as_ref())
        .map(|code| code.code.clone())
        .expect("the challenge delivered a code")
}

/// A pool that admits the text-message factor as a first one and can send its
/// codes, with one app client enabling the choice-based flow: answers the pool id
/// and the client id.
async fn pool_and_client(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "UserPoolTier": "ESSENTIALS",
            "Policies": {
                "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD", "SMS_OTP"] },
            },
            "SmsConfiguration": { "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant" },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "choice-client",
            "ExplicitAuthFlows": ["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    (user_pool_id, client_id)
}

/// Create `username` with a permanent password and, where `phone_number` is
/// given, that number as a VERIFIED attribute.
async fn user(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    phone_number: Option<&str>,
) {
    let attributes: Vec<Value> = phone_number
        .map(|number| {
            vec![
                json!({ "Name": "phone_number", "Value": number }),
                json!({ "Name": "phone_number_verified", "Value": "true" }),
            ]
        })
        .unwrap_or_default();
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "MessageAction": "SUPPRESS",
            "UserAttributes": attributes,
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
}

/// Which call names the text-message factor.
#[derive(Clone, Copy)]
enum Door {
    /// `InitiateAuth` naming it as its `PREFERRED_CHALLENGE`.
    Preference,
    /// The `SELECT_CHALLENGE` response naming it as its `ANSWER`.
    Selection,
}

/// Name the factor through `door` for `username` and answer what the call
/// answered.
async fn name_the_factor(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    door: Door,
) -> (u16, Value) {
    match door {
        Door::Preference => {
            call(
                router,
                "InitiateAuth",
                &json!({
                    "ClientId": client_id,
                    "AuthFlow": "USER_AUTH",
                    "AuthParameters": {
                        "USERNAME": username,
                        "PREFERRED_CHALLENGE": "SMS_OTP",
                    },
                }),
            )
            .await
        }
        Door::Selection => {
            let choice = ok(
                router,
                "InitiateAuth",
                &json!({
                    "ClientId": client_id,
                    "AuthFlow": "USER_AUTH",
                    "AuthParameters": { "USERNAME": username },
                }),
            )
            .await;
            let session = choice["Session"]
                .as_str()
                .unwrap_or_else(|| panic!("the choice carries a session: {choice}"))
                .to_string();
            call(
                router,
                "RespondToAuthChallenge",
                &json!({
                    "ClientId": client_id,
                    "ChallengeName": "SELECT_CHALLENGE",
                    "Session": session,
                    "ChallengeResponses": { "USERNAME": username, "ANSWER": "SMS_OTP" },
                }),
            )
            .await
        }
    }
}

#[tokio::test]
async fn naming_the_text_message_factor_delivers_a_code_that_signs_the_user_in() {
    let (router, engine) = router_and_engine();
    let (user_pool_id, client_id) = pool_and_client(&router, "sms-otp-first-factor").await;

    for (index, (case, door)) in [
        ("InitiateAuth naming it as the preference", Door::Preference),
        (
            "the SELECT_CHALLENGE response naming it as the answer",
            Door::Selection,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let username = format!("ada-{index}");
        user(&router, &user_pool_id, &username, Some(PHONE_NUMBER)).await;

        let (status, payload) = name_the_factor(&router, &client_id, &username, door).await;
        assert_eq!(
            (status, payload["ChallengeName"].as_str()),
            (200, Some("SMS_OTP")),
            "case {case:?}: the text-message challenge must be served, got {status} with \
             {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: an outstanding challenge issues no tokens, got {payload}"
        );
        // The delivery is reported as this API reports every sent code: the
        // medium, and the stored number masked.
        assert_eq!(
            payload["ChallengeParameters"]["CODE_DELIVERY_DELIVERY_MEDIUM"].as_str(),
            Some("SMS"),
            "case {case:?}: the challenge reports the medium the code travelled over, got \
             {payload}"
        );
        let destination = payload["ChallengeParameters"]["CODE_DELIVERY_DESTINATION"]
            .as_str()
            .unwrap_or("<none>")
            .to_string();
        assert!(
            destination.contains('*') && destination != PHONE_NUMBER,
            "case {case:?}: the reported destination is masked, got {destination:?}"
        );
        let session = payload["Session"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session: {payload}"))
            .to_string();

        // The code the challenge delivered is a one-time password of the sign-in
        // challenges: eight decimal digits.
        let code = session_code(&engine, &session);
        assert!(
            code.len() == SIGN_IN_CODE_DIGITS && code.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected a {SIGN_IN_CODE_DIGITS}-digit code, got {code:?}"
        );

        // A value that is not the delivered code answers nothing, and the
        // challenge stands.
        let wrong = "0".repeat(SIGN_IN_CODE_DIGITS);
        let wrong = if wrong == code {
            "1".repeat(SIGN_IN_CODE_DIGITS)
        } else {
            wrong
        };
        let (status, payload) = call(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": &client_id,
                "ChallengeName": "SMS_OTP",
                "Session": &session,
                "ChallengeResponses": { "USERNAME": &username, "SMS_OTP_CODE": wrong },
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (REFUSED, "CodeMismatchException", INVALID_AUTH_STATE),
            "case {case:?}: a wrong code must be refused, got {status} with {payload}"
        );

        // And the delivered one completes the sign-in on the same session.
        let answered = ok(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": &client_id,
                "ChallengeName": "SMS_OTP",
                "Session": &session,
                "ChallengeResponses": { "USERNAME": &username, "SMS_OTP_CODE": &code },
            }),
        )
        .await;
        for member in ["AccessToken", "IdToken", "RefreshToken"] {
            assert!(
                answered["AuthenticationResult"][member]
                    .as_str()
                    .is_some_and(|token| !token.is_empty()),
                "case {case:?}: the completed sign-in carries a {member}, got {answered}"
            );
        }
        assert!(
            answered.get("ChallengeName").is_none(),
            "case {case:?}: a completed sign-in owes no further challenge, got {answered}"
        );
    }
}

#[tokio::test]
async fn the_text_message_factor_needs_a_verified_number_to_deliver_to() {
    let (router, _engine) = router_and_engine();
    let (user_pool_id, client_id) = pool_and_client(&router, "sms-otp-no-number").await;
    // A user holding no phone number at all: there is no verified destination
    // the code could be addressed to.
    let username = "grace";
    user(&router, &user_pool_id, username, None).await;

    // The factor is not offered to this user at all, so the preference is
    // dropped for the choice between the factors it can present.
    let (status, payload) = name_the_factor(&router, &client_id, username, Door::Preference).await;
    assert_eq!(
        (status, payload["ChallengeName"].as_str()),
        (200, Some("SELECT_CHALLENGE")),
        "case \"a preference for a factor the user cannot present\": the sign-in falls back to \
         the choice, got {status} with {payload}"
    );
    let offered: Vec<String> = payload["AvailableChallenges"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(str::to_string))
        .collect();
    assert!(
        !offered.iter().any(|challenge| challenge == "SMS_OTP"),
        "case \"a preference for a factor the user cannot present\": the choice does not offer \
         it, got {offered:?}"
    );

    // And a SELECTION of it names a challenge this sign-in cannot serve.
    let (status, payload) = name_the_factor(&router, &client_id, username, Door::Selection).await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            "InvalidParameterException",
            "The selected challenge is not available."
        ),
        "case \"a selection of a factor the user cannot present\": expected the \
         unavailable-choice refusal, got {status} with {payload}"
    );
}
