// SPDX-License-Identifier: CC0-1.0

//! Create on the control plane, then USE on the data plane: the whole point of the broker's
//! data plane, driven over HTTP through the same `MultiServiceRouter` the emulator serves
//! with, over the two planes and the Secrets Manager a provider's key really lives in.
//!
//! The rule under test: a data-plane operation RESOLVES the `credentialProviderArn` it is
//! given against the credential providers the plane that OWNS one holds, serving a provider
//! that reports `READY` and refusing every other ARN with the modelled
//! `ResourceNotFoundException`. Nothing is seeded here: the pool, the provider and the secret
//! are created through the front doors of the services that own them, and the ARN under test
//! is the one the control plane itself minted and reported.
//!
//! What follows from it, and is asserted here:
//!
//! * `GetApiKey` answers the key the referenced secret holds, under the JSON key the provider
//!   was configured with, and follows that secret when its owner rotates it;
//! * `GetOAuthToken` vends a token for a provider created with the grant it names, holds that
//!   token until `forceAuthentication` bypasses the cache, and refuses a grant the provider's
//!   own `allowedGrantTypes` does not carry;
//! * a provider the control plane has deleted stops resolving, in AWS's own wording.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::consent_flow::{Answer, Broker, CLIENT_CREDENTIALS, TOKEN_EXCHANGE};

/// The fixed text AWS words a credential provider it holds none of with, which the
/// `credentialProviderArn` from the request follows verbatim.
const PROVIDER_NOT_FOUND_PREFIX: &str = "Credential provider not found: ";

/// The `ValidationExceptionReason` a grant the provider does not allow is refused with
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
const GRANT_TYPE_NOT_ALLOWED: &str = "GRANT_TYPE_NOT_ALLOWED";

/// The OAuth client the provider under test is created with, which is the client every token
/// obtained from it is issued to.
const CREATED_CLIENT_ID: &str = "client-created-on-the-control-plane";

/// The value the claim `name` carries in the compact JOSE access token `token`: three
/// `.`-separated segments, the second of which is the base64url-encoded claim set (RFC 7515
/// §3.1), read with the workspace's one base64url reader.
fn claim(token: &str, name: &str) -> String {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "the token must be a compact JOSE value, got {token:?}"
    );
    let decoded = service_common::jwt::decode_base64url(segments[1])
        .unwrap_or_else(|| panic!("the claim set must be base64url, got {token:?}"));
    let claims: Value = serde_json::from_slice(&decoded)
        .unwrap_or_else(|error| panic!("the claim set must be JSON: {error}"));
    claims
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// How long a poll waits for a condition the clock owes before giving up. Generous: it bounds
/// a CONDITION, never the speed of the host.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look in such a poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `CreateCredentialProviderPool` and the provider operations of the control plane, by the
/// routes its own model declares.
const CREATE_POOL_ROUTE: &str = "/CreateCredentialProviderPool";
const GET_POOL_ROUTE: &str = "/GetCredentialProviderPool";
const CREATE_PROVIDER_ROUTE: &str = "/CreateCredentialProvider";
const GET_PROVIDER_ROUTE: &str = "/GetCredentialProvider";
const DELETE_PROVIDER_ROUTE: &str = "/DeleteCredentialProvider";

/// The terminal status a created resource settles to, as the control plane reports it.
const STATUS_READY: &str = "READY";

/// A pool of this account, created through the control plane's own front door and polled to
/// `READY` the way its documentation says to ("poll until the status is READY"). Answers the
/// pool id it minted.
pub(crate) async fn ready_pool(broker: &Broker, case: &str, name: &str) -> String {
    let created = broker.control(CREATE_POOL_ROUTE, &json!({"name": name})).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: the pool create must be accepted, got {created:?}"
    );
    let pool_id = created.text("credentialProviderPoolId");
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let read = broker
            .control(
                GET_POOL_ROUTE,
                &json!({"credentialProviderPoolIdentifier": &pool_id}),
            )
            .await;
        if read.text("status") == STATUS_READY {
            return pool_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the pool must reach {STATUS_READY}, last read {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A provider in `pool_id`, created through the control plane with `configuration` and polled
/// to `READY`. Answers the read of the settled provider, whose `credentialProviderArn` is the
/// ARN the data plane is then called with.
pub(crate) async fn ready_provider(
    broker: &Broker,
    case: &str,
    pool_id: &str,
    name: &str,
    configuration: &Value,
) -> Answer {
    let created = broker
        .control(
            CREATE_PROVIDER_ROUTE,
            &json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": name,
                "providerConfigurationInput": configuration,
            }),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: the provider create must be accepted, got {created:?}"
    );
    let provider_id = created.text("credentialProviderId");
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let read = broker
            .control(
                GET_PROVIDER_ROUTE,
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": &provider_id,
                }),
            )
            .await;
        if read.text("status") == STATUS_READY {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the provider must reach {STATUS_READY}, last read {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: `GetApiKey` on a provider the control plane created answers the key held in the
/// secret that provider references, and keeps following that secret.
///
/// The rows differ along what the rule generalises over: the JSON key the caller's secret
/// holds the value under, and the shape of the key itself.
#[tokio::test]
async fn a_created_api_key_provider_vends_the_key_its_secret_holds() {
    let broker = Broker::new().await;
    let pool_id = ready_pool(&broker, "api key providers", "created-api-key-pool").await;

    let rows: &[(&str, &str, &str)] = &[
        ("a key under the caller's own member", "partnerKey", "pk-live-0001"),
        ("a key under another member", "api_key.value", "A1b2-_%&/=+"),
        ("a key of non-ASCII text", "clé", "clé-d'accès-日本語"),
    ];

    for (index, (case, json_key, api_key)) in rows.iter().enumerate() {
        let secret_arn = broker
            .owned_secret(&format!("partner/key-{index}"), json_key, api_key)
            .await;
        let provider = ready_provider(
            &broker,
            case,
            &pool_id,
            &format!("partner-{index}"),
            &json!({
                "apiKeyConfiguration": {
                    "apiKeySecretInput": {
                        "apiKeySecretReference": {"secretId": &secret_arn, "jsonKey": json_key}
                    }
                }
            }),
        )
        .await;
        // What the control plane reports for it, which is what the data plane resolves: an
        // API_KEY provider whose key lives in a secret the CALLER owns.
        assert_eq!(
            provider.text("providerType"),
            "API_KEY",
            "case {case:?}: the created provider must be an API_KEY provider, got {provider:?}"
        );
        assert_eq!(
            provider.deep(
                "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretSource"
            ),
            "EXTERNAL",
            "case {case:?}: the provider's secret must be the caller's own, got {provider:?}"
        );
        assert_eq!(
            provider.deep(
                "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretJsonKey"
            ),
            *json_key,
            "case {case:?}: the provider must record the caller's JSON key, got {provider:?}"
        );
        let arn = provider.text("credentialProviderArn");

        let vended = broker.get_api_key(&arn).await;
        assert_eq!(
            vended.status, 200,
            "case {case:?}: GetApiKey on the provider just created must answer 200, got \
             {vended:?}"
        );
        assert_eq!(
            vended.text("apiKey"),
            *api_key,
            "case {case:?}: the key answered must be the one the referenced secret holds"
        );

        // The broker holds no copy of the key: the secret's owner rotates it, and the next
        // call answers the value the secret holds now.
        let rotated = format!("{api_key}-rotated");
        broker.rotate_secret(&secret_arn, json_key, &rotated).await;
        let after = broker.get_api_key(&arn).await;
        assert_eq!(
            after.text("apiKey"),
            rotated,
            "case {case:?}: GetApiKey must follow the referenced secret, got {after:?}"
        );

        // And a provider the control plane has deleted stops resolving, in AWS's wording.
        let deleted = broker
            .control(
                DELETE_PROVIDER_ROUTE,
                &json!({
                    "credentialProviderPoolIdentifier": &pool_id,
                    "credentialProviderIdentifier": &arn,
                }),
            )
            .await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?}: the delete must be accepted, got {deleted:?}"
        );
        let refused = await_not_found(&broker, case, &arn).await;
        assert_eq!(
            refused.text("message"),
            format!("{PROVIDER_NOT_FOUND_PREFIX}{arn}"),
            "case {case:?}: the refusal must carry AWS's wording, got {refused:?}"
        );
        assert!(
            !refused.has("apiKey"),
            "case {case:?}: a refusal carries no key, got {refused:?}"
        );
    }
}

/// `GetApiKey` on `arn` once the deletion the control plane accepted has finished, which is
/// when the provider is gone from the plane that owns it. Answers that refusal.
async fn await_not_found(broker: &Broker, case: &str, arn: &str) -> Answer {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let answered = broker.get_api_key(arn).await;
        if answered.status == 404 {
            assert_eq!(
                answered.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: a deleted provider must be a ResourceNotFoundException, got \
                 {answered:?}"
            );
            return answered;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: a deleted provider must stop resolving, last answer {answered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: `GetOAuthToken` on a provider the control plane created vends a token for a grant
/// that provider allows, holds it until the caller bypasses the cache, and refuses a grant
/// the provider's own list does not carry.
#[tokio::test]
async fn a_created_oauth_provider_vends_caches_and_refuses_by_its_own_grant_list() {
    let broker = Broker::new().await;
    let pool_id = ready_pool(&broker, "oauth providers", "created-oauth-pool").await;
    let provider = ready_provider(
        &broker,
        "a provider allowing only the workload grant",
        &pool_id,
        "workload-only",
        &json!({
            "oauthConfiguration": {
                "allowedGrantTypes": [CLIENT_CREDENTIALS],
                "vendorConfigurationInput": {
                    "githubConfiguration": {
                        "clientAuthenticationConfiguration": {
                            "clientId": CREATED_CLIENT_ID,
                            "clientSecret": {"clientSecret": "gh-secret-value"},
                        }
                    }
                },
            }
        }),
    )
    .await;
    assert_eq!(
        provider.text("providerType"),
        "OAUTH",
        "the created provider must be an OAUTH provider, got {provider:?}"
    );
    let arn = provider.text("credentialProviderArn");

    // The grant the provider allows: a token, and the SAME token while it is held.
    let vended = broker
        .get_token(&json!({"credentialProviderArn": &arn, "grantType": CLIENT_CREDENTIALS}))
        .await;
    assert_eq!(
        vended.status, 200,
        "the provider just created must vend a token, got {vended:?}"
    );
    let token = vended.text("accessToken");
    assert!(
        !token.is_empty(),
        "the answer must carry an access token, got {vended:?}"
    );
    assert!(
        vended.expires_at().is_some(),
        "the answer must carry the token's expiry, got {vended:?}"
    );
    // The token was issued TO the OAuth client the provider was created with: "client_id:
    // REQUIRED" of a JWT access token (RFC 9068 §2.2).
    assert_eq!(
        claim(&token, "client_id"),
        CREATED_CLIENT_ID,
        "the token must name the client the provider authenticates as, got {vended:?}"
    );
    assert_eq!(
        claim(&token, "iss"),
        arn,
        "the token must name the provider it was obtained from, got {vended:?}"
    );

    let again = broker
        .get_token(&json!({"credentialProviderArn": &arn, "grantType": CLIENT_CREDENTIALS}))
        .await;
    assert_eq!(
        again.text("accessToken"),
        token,
        "a call made while the token is held must answer that token, got {again:?}"
    );

    // "set forceAuthentication to bypass the cache and force a fresh request".
    let forced = broker
        .get_token(&json!({
            "credentialProviderArn": &arn,
            "grantType": CLIENT_CREDENTIALS,
            "forceAuthentication": true,
        }))
        .await;
    assert_eq!(
        forced.status, 200,
        "a forced call must vend a token, got {forced:?}"
    );
    assert_ne!(
        forced.text("accessToken"),
        token,
        "a forced call must obtain a NEW token, got {forced:?}"
    );

    // A grant the provider's own `allowedGrantTypes` does not carry is refused, whichever of
    // the modelled grants it is.
    for grant in [TOKEN_EXCHANGE, "JWT_AUTHORIZATION_GRANT"] {
        let refused = broker
            .get_token(&json!({"credentialProviderArn": &arn, "grantType": grant}))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {grant:?}: a grant the provider does not allow must be refused, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {grant:?}: the refusal must be a ValidationException, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            GRANT_TYPE_NOT_ALLOWED,
            "case {grant:?}: the refusal must state why, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            format!(
                "Grant type '{grant}' is not allowed for this credential provider. \
                 Allowed: [{CLIENT_CREDENTIALS}]"
            ),
            "case {grant:?}: the refusal must name the refused grant and the allowed ones, \
             got {refused:?}"
        );
        assert!(
            !refused.has("accessToken"),
            "case {grant:?}: a refusal carries no token, got {refused:?}"
        );
    }
}

/// RULE: the token a provider's own authorization server issued names THAT server as its
/// issuer — for a provider whose vendor is an Amazon Cognito user pool, the issuer AWS
/// documents for that pool.
#[tokio::test]
async fn the_token_names_the_authorization_server_that_issued_it() {
    let broker = Broker::new().await;
    let pool_id = ready_pool(&broker, "cognito providers", "created-cognito-pool").await;

    // Rows: the Region the user pool is in, which is the pool's own when the configuration
    // names one and the request's otherwise.
    let rows: &[(&str, Option<&str>, &str)] = &[
        ("a pool in the Region the request was signed for", None, "us-east-1"),
        ("a pool in another Region", Some("eu-west-1"), "eu-west-1"),
    ];

    for (index, (case, cognito_region, expected_region)) in rows.iter().enumerate() {
        let user_pool_id = format!("{expected_region}_pool{index}");
        let mut cognito = json!({
            "userPoolId": &user_pool_id,
            "clientAuthenticationConfiguration": {
                "clientId": CREATED_CLIENT_ID,
                "clientSecret": {"clientSecret": "cognito-secret-value"},
            },
        });
        if let Some(region) = cognito_region {
            cognito["cognitoRegion"] = json!(region);
        }
        let provider = ready_provider(
            &broker,
            case,
            &pool_id,
            &format!("cognito-{index}"),
            &json!({
                "oauthConfiguration": {
                    "allowedGrantTypes": [CLIENT_CREDENTIALS],
                    "vendorConfigurationInput": {"cognitoConfiguration": cognito},
                }
            }),
        )
        .await;
        let arn = provider.text("credentialProviderArn");

        let vended = broker
            .get_token(&json!({"credentialProviderArn": &arn, "grantType": CLIENT_CREDENTIALS}))
            .await;
        assert_eq!(
            vended.status, 200,
            "case {case:?}: the provider must vend a token, got {vended:?}"
        );
        let issuer = claim(&vended.text("accessToken"), "iss");
        assert_eq!(
            issuer,
            format!("https://cognito-idp.{expected_region}.amazonaws.com/{user_pool_id}"),
            "case {case:?}: the token must name the user pool that issued it, got {issuer:?}"
        );
    }
}
