// SPDX-License-Identifier: CC0-1.0

//! What a sign-in is refused with when it carries no `AuthParameters` for its flow at all,
//! over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<operation>`).
//!
//! RULE under test: **a sign-in request that never sent the `AuthParameters` member is
//! refused by the service's own request validation, for the member it found nothing at; one
//! that sent that member EMPTY is refused for the parameters it holds none of; and only a map
//! that carries entries can have one of its entries named** — three request shapes, three
//! findings, all of them `InvalidParameterException` with HTTP 400. A client validating its
//! request shape derives what to fix from the sentence, so being told to add a key to a
//! container it never sent sends it down the wrong path.
//!
//! The rows span what the rule generalises over: the OPERATION the sign-in was made to
//! (`InitiateAuth` and `AdminInitiateAuth`, whose `AuthParameters` is the same member of the
//! same shape, `smithy_query(query="operation",operation="InitiateAuth,AdminInitiateAuth")`),
//! the `AuthFlow` the request names — the parameters are per flow, so the finding may not
//! be — and the shape of the map: absent, empty, and carrying entries while missing the one
//! the flow requires.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use crate::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The class every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// What the service's own request validation says for the `AuthParameters` member a request
/// never sent: the member named as the wire spells it.
const MEMBER_MUST_NOT_BE_NULL: &str = "1 validation error detected: Value at 'authParameters' \
                                       failed to satisfy constraint: Member must not be null";

/// What it says for a map that was sent and holds no parameter at all.
const MISSING_AUTH_PARAMETERS: &str = "Missing required parameter auth parameters.";

/// Which sign-in operation one row drives, with the members it names the pool and the client
/// by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignIn {
    /// The self-service sign-in, which names the app client alone.
    Client,
    /// The administrative sign-in, which names the pool beside it.
    Administrative,
}

impl SignIn {
    /// The operation name an `X-Amz-Target` carries.
    fn operation(self) -> &'static str {
        match self {
            Self::Client => "InitiateAuth",
            Self::Administrative => "AdminInitiateAuth",
        }
    }
}

/// One row: the case, the operation, the `AuthFlow`, the `AuthParameters` the request carries
/// (`None` for a request that never sent the member), and the sentence it earns.
type Row<'r> = (&'r str, SignIn, &'r str, Option<Value>, &'r str);

#[tokio::test]
async fn a_sign_in_states_what_it_carried_no_auth_parameters_as() {
    let router = router();
    let created = ok(&router, "CreateUserPool", &json!({ "PoolName": "shape-pool" })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "shape-client",
            "ExplicitAuthFlows": [
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_USER_SRP_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();

    let rows: Vec<Row<'_>> = vec![
        (
            "a password sign-in that never sent the member",
            SignIn::Client,
            "USER_PASSWORD_AUTH",
            None,
            MEMBER_MUST_NOT_BE_NULL,
        ),
        (
            "a password sign-in that sent the member empty",
            SignIn::Client,
            "USER_PASSWORD_AUTH",
            Some(json!({})),
            MISSING_AUTH_PARAMETERS,
        ),
        (
            "a password sign-in whose map names no user",
            SignIn::Client,
            "USER_PASSWORD_AUTH",
            Some(json!({ "PASSWORD": "Passw0rd!2024" })),
            "Missing required parameter USERNAME",
        ),
        (
            "a refresh exchange that never sent the member",
            SignIn::Client,
            "REFRESH_TOKEN_AUTH",
            None,
            MEMBER_MUST_NOT_BE_NULL,
        ),
        (
            "a refresh exchange that sent the member empty",
            SignIn::Client,
            "REFRESH_TOKEN_AUTH",
            Some(json!({})),
            MISSING_AUTH_PARAMETERS,
        ),
        (
            "a refresh exchange whose map names no token",
            SignIn::Client,
            "REFRESH_TOKEN_AUTH",
            Some(json!({ "USERNAME": "jane" })),
            "Missing required parameter REFRESH_TOKEN",
        ),
        (
            "a secure-remote-password sign-in that never sent the member",
            SignIn::Client,
            "USER_SRP_AUTH",
            None,
            MEMBER_MUST_NOT_BE_NULL,
        ),
        (
            "a secure-remote-password sign-in whose map names no public value",
            SignIn::Client,
            "USER_SRP_AUTH",
            Some(json!({ "USERNAME": "jane" })),
            "Missing required parameter SRP_A",
        ),
        (
            "an administrative sign-in that never sent the member",
            SignIn::Administrative,
            "ADMIN_USER_PASSWORD_AUTH",
            None,
            MEMBER_MUST_NOT_BE_NULL,
        ),
        (
            "an administrative sign-in that sent the member empty",
            SignIn::Administrative,
            "ADMIN_USER_PASSWORD_AUTH",
            Some(json!({})),
            MISSING_AUTH_PARAMETERS,
        ),
        (
            "an administrative sign-in whose map names no user",
            SignIn::Administrative,
            "ADMIN_USER_PASSWORD_AUTH",
            Some(json!({ "PASSWORD": "Passw0rd!2024" })),
            "Missing required parameter USERNAME",
        ),
        (
            "an administrative refresh exchange that sent the member empty",
            SignIn::Administrative,
            "REFRESH_TOKEN_AUTH",
            Some(json!({})),
            MISSING_AUTH_PARAMETERS,
        ),
    ];

    for (case, sign_in, auth_flow, auth_parameters, sentence) in rows {
        let mut body = json!({ "ClientId": client_id, "AuthFlow": auth_flow });
        if let Some(target) = body.as_object_mut() {
            if sign_in == SignIn::Administrative {
                target.insert("UserPoolId".to_string(), json!(user_pool_id));
            }
            if let Some(auth_parameters) = auth_parameters {
                target.insert("AuthParameters".to_string(), auth_parameters);
            }
        }
        let (status, payload) = call(&router, sign_in.operation(), &body).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, INVALID_PARAMETER, sentence),
            "case {case:?}: expected 400 {INVALID_PARAMETER} {sentence:?}, got {status} with \
             {payload}"
        );
    }
}
