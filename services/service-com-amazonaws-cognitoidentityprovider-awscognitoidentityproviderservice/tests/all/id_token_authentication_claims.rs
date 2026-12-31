// SPDX-License-Identifier: CC0-1.0

//! What an identity token states about the AUTHENTICATION that minted it, over the wire
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: the identity token of a sign-in states the authentication methods that sign-in
//! proved (`amr`, the references RFC 8176 §2 names them by, space-delimited where a sign-in
//! proved several) and the pool's own name for the authentication context class those methods
//! satisfy (`acr`) — and the ACCESS token of the same sign-in states that level too, since
//! "Amazon Cognito reports the name of the level that a user meets in the `acr` token claim"
//! (`smithy_query(query="shape",shape="AcrConfigurationType")`), while the METHODS stay the
//! identity token's.
//!
//! "Amazon Cognito defines four fixed authentication context class reference (ACR) levels
//! that represent increasing authentication assurance. The combination of authentication
//! factors that satisfies each level is fixed and you can't change it. With this
//! configuration, you customize only the URI name that Amazon Cognito reports for each level
//! in the `acr` token claim. You can override a subset of the levels. By default, the levels
//! are named `urn:cognito:loa:1` through `urn:cognito:loa:4`"
//! (`smithy_query(query="doc",shape="CreateUserPoolRequest",member="AcrConfiguration")`), so
//! the LEVEL follows from the factors the sign-in proved and the NAME is the pool's.
//!
//! The rows span what the rule generalises over, so no row is the rule: the SURFACE the
//! sign-in was made through (the self-service `InitiateAuth` and the administrative
//! `AdminInitiateAuth`), the CHALLENGE a sign-in completed on (none, and the password an
//! administrator-created user has to choose), whether the pool RENAMED the level the sign-in
//! meets, the EXCHANGE that minted the token (the sign-in itself and a refresh of it) and the
//! TOKEN KIND the claims are read off (the identity token, and the access token beside it).
//!
//! Which methods each challenge proves, and which level any number of them meets, is the
//! pure rule of `src/state/authentication_context.rs`, asserted there over every challenge
//! name this API completes a sign-in on.

use serde_json::{json, Map, Value};

use crate::error_wire::{ok, router};
use crate::group_role_claims::claims_of;

/// The password every user of this suite holds, inside the pool's default policy.
const PASSWORD: &str = "Str0ng-Passw0rd!";

/// The password an administrator-created user is given to sign in with once.
const TEMPORARY_PASSWORD: &str = "Temp0rary-Passw0rd!";

/// The claim an identity token states its authentication methods under (OpenID Connect
/// Core 1.0 §2 defines it as the identifiers of "authentication methods used in the
/// authentication").
const METHODS_CLAIM: &str = "amr";

/// The claim an identity token states its authentication context class under.
const CONTEXT_CLAIM: &str = "acr";

/// The method reference a password-verifying sign-in proves (RFC 8176 §2 `pwd`).
const PASSWORD_METHOD: &str = "pwd";

/// The name the service gives the lowest ACR level, which a single-factor sign-in meets; see
/// the module docs for the source of the default names.
const DEFAULT_LEVEL_1: &str = "urn:cognito:loa:1";

/// The key the lowest ACR level is configured under (`AcrLevelKeyType`, `^Level[1-4]$`).
const LEVEL_1_KEY: &str = "Level1";

/// A pool whose ACR level names a row renamed, for the row that renames one.
const RENAMED_LEVEL_1: &str = "urn:example:acr:lowest";

/// The methods an identity token's `amr` claim states, as the references it names.
fn stated_methods(case: &str, id_token: &str) -> Vec<String> {
    let claims = claims_of(id_token);
    claims
        .get(METHODS_CLAIM)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the identity token states its methods, got {claims}")
        })
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// The name an identity token's `acr` claim states.
fn stated_context(case: &str, id_token: &str) -> String {
    let claims = claims_of(id_token);
    claims
        .get(CONTEXT_CLAIM)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the identity token states its context class, got {claims}")
        })
        .to_string()
}

/// A pool named `name`, renaming the lowest ACR level when `renamed`, with one app client
/// that allows every flow this suite drives. Answers the pool id and the client id.
async fn pool_with_client(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    renamed: bool,
) -> (String, String) {
    let mut body = Map::new();
    body.insert("PoolName".to_string(), json!(name));
    if renamed {
        body.insert(
            "AcrConfiguration".to_string(),
            json!({ LEVEL_1_KEY: { "AcrValue": RENAMED_LEVEL_1 } }),
        );
    }
    let created = ok(router, "CreateUserPool", &Value::Object(body)).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create mints a pool id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "authentication-claims-client",
            "ExplicitAuthFlows": [
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create mints a client id, got {client}"))
        .to_string();
    (user_pool_id, client_id)
}

/// `username` in `user_pool_id`, holding [`PASSWORD`] permanently.
async fn user_with_password(
    router: &smithy_server_runtime::MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
) {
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
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
}

/// Which surface a row signs in through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// `InitiateAuth` with `USER_PASSWORD_AUTH`, the self-service password flow.
    SelfService,
    /// `AdminInitiateAuth` with `ADMIN_USER_PASSWORD_AUTH`, the administrative one.
    Administrative,
}

/// One row: how the sign-in is made and what the identity token must then state.
struct Row {
    case: &'static str,
    surface: Surface,
    /// Whether the pool renames the level the sign-in meets.
    renamed: bool,
    /// Whether the user has to choose a password at this sign-in, which is the challenge an
    /// administrator-created user's first sign-in answers.
    owes_a_new_password: bool,
    /// The name the `acr` claim must then carry.
    context: &'static str,
}

#[tokio::test]
async fn an_identity_token_states_the_methods_its_sign_in_proved_and_the_level_they_meet() {
    let rows: &[Row] = &[
        Row {
            case: "a self-service password sign-in",
            surface: Surface::SelfService,
            renamed: false,
            owes_a_new_password: false,
            context: DEFAULT_LEVEL_1,
        },
        Row {
            case: "an administrative password sign-in",
            surface: Surface::Administrative,
            renamed: false,
            owes_a_new_password: false,
            context: DEFAULT_LEVEL_1,
        },
        Row {
            case: "a sign-in on a pool that renamed the level it meets",
            surface: Surface::SelfService,
            renamed: true,
            owes_a_new_password: false,
            context: RENAMED_LEVEL_1,
        },
        Row {
            case: "a sign-in completed by choosing a new password",
            surface: Surface::Administrative,
            renamed: false,
            owes_a_new_password: true,
            context: DEFAULT_LEVEL_1,
        },
        Row {
            case: "a renamed level reached through the password challenge",
            surface: Surface::Administrative,
            renamed: true,
            owes_a_new_password: true,
            context: RENAMED_LEVEL_1,
        },
    ];

    let router = router();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (user_pool_id, client_id) =
            pool_with_client(&router, &format!("authentication-claims-{index}"), row.renamed).await;
        let username = format!("signed-in-{index}");

        let result = if row.owes_a_new_password {
            // An administrator-created user signs in once with the temporary password and
            // completes the sign-in by choosing its own, which is the challenge that
            // verifies a password and completes the sign-in in one answer.
            ok(
                &router,
                "AdminCreateUser",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "Username": &username,
                    "TemporaryPassword": TEMPORARY_PASSWORD,
                }),
            )
            .await;
            let started = ok(
                &router,
                "AdminInitiateAuth",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "ClientId": &client_id,
                    "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                    "AuthParameters": {
                        "USERNAME": &username,
                        "PASSWORD": TEMPORARY_PASSWORD,
                    },
                }),
            )
            .await;
            assert_eq!(
                started["ChallengeName"].as_str(),
                Some("NEW_PASSWORD_REQUIRED"),
                "case {case:?}: expected the new-password challenge, got {started}"
            );
            let session = started["Session"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the challenge is sessioned, got {started}"))
                .to_string();
            let answered = ok(
                &router,
                "AdminRespondToAuthChallenge",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "ClientId": &client_id,
                    "ChallengeName": "NEW_PASSWORD_REQUIRED",
                    "Session": session,
                    "ChallengeResponses": {
                        "USERNAME": &username,
                        "NEW_PASSWORD": PASSWORD,
                    },
                }),
            )
            .await;
            answered["AuthenticationResult"].clone()
        } else {
            user_with_password(&router, &user_pool_id, &username).await;
            let signed_in = match row.surface {
                Surface::SelfService => {
                    ok(
                        &router,
                        "InitiateAuth",
                        &json!({
                            "ClientId": &client_id,
                            "AuthFlow": "USER_PASSWORD_AUTH",
                            "AuthParameters": { "USERNAME": &username, "PASSWORD": PASSWORD },
                        }),
                    )
                    .await
                }
                Surface::Administrative => {
                    ok(
                        &router,
                        "AdminInitiateAuth",
                        &json!({
                            "UserPoolId": &user_pool_id,
                            "ClientId": &client_id,
                            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                            "AuthParameters": { "USERNAME": &username, "PASSWORD": PASSWORD },
                        }),
                    )
                    .await
                }
            };
            signed_in["AuthenticationResult"].clone()
        };

        let id_token = result["IdToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the sign-in mints an id token, got {result}"))
            .to_string();
        let methods = stated_methods(case, &id_token);
        assert_eq!(
            methods,
            vec![PASSWORD_METHOD.to_string()],
            "case {case:?}: expected the password as the one method proved, got {methods:?}"
        );
        let context = stated_context(case, &id_token);
        assert_eq!(
            context, row.context,
            "case {case:?}: expected the level named {:?}, got {context:?}",
            row.context
        );

        // The ACCESS token of the same sign-in reports the LEVEL that sign-in met, which is
        // what a relying party authorizing on it reads the assurance off; the METHODS are the
        // identity token's, so `amr` is not on it.
        let access_token = result["AccessToken"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: the sign-in mints an access token, got {result}")
        });
        let access_claims = claims_of(access_token);
        assert_eq!(
            access_claims.get(CONTEXT_CLAIM).and_then(Value::as_str),
            Some(row.context),
            "case {case:?}: expected the access token to report the level named {:?}, got \
             {access_claims}",
            row.context
        );
        assert!(
            access_claims.get(METHODS_CLAIM).is_none(),
            "case {case:?}: expected no {METHODS_CLAIM:?} claim on the access token, got \
             {access_claims}"
        );

        // A REFRESH of that sign-in mints another identity token of the SAME sign-in, so it
        // states the authentication that sign-in performed rather than restating none: the
        // exchange proved no factor of its own.
        let refresh_token = result["RefreshToken"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: the sign-in mints a refresh token, got {result}")
        });
        let refreshed = ok(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": &client_id,
                "AuthFlow": "REFRESH_TOKEN_AUTH",
                "AuthParameters": { "REFRESH_TOKEN": refresh_token },
            }),
        )
        .await;
        let refreshed_id_token = refreshed["AuthenticationResult"]["IdToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the refresh mints an id token, got {refreshed}"))
            .to_string();
        let refreshed_methods = stated_methods(case, &refreshed_id_token);
        assert_eq!(
            refreshed_methods, methods,
            "case {case:?}: expected the refreshed token to state the same methods {methods:?}, \
             got {refreshed_methods:?}"
        );
        let refreshed_context = stated_context(case, &refreshed_id_token);
        assert_eq!(
            refreshed_context, context,
            "case {case:?}: expected the refreshed token to state the same level {context:?}, \
             got {refreshed_context:?}"
        );
    }
}
