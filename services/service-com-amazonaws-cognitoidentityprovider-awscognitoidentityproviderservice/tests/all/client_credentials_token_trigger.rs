// SPDX-License-Identifier: CC0-1.0

//! The pre-token-generation trigger of a MACHINE-TO-MACHINE token: the access token
//! `GetClientToken` issues to an app client of the pool, and what a pool's trigger function
//! puts into it.
//!
//! RULE under test: a pool's `LambdaConfig` names "a collection of user pool Lambda triggers.
//! Amazon Cognito invokes triggers at several possible stages of user pool operations.
//! Triggers can modify the outcome of the operations that invoked them" (`LambdaConfigType`,
//! this service's model), and the stage that mints the token of a client-credentials grant is
//! one of them: the generation is handed to the pool's pre-token-generation function with the
//! `triggerSource` of THAT stage and the scopes the grant authorized, and the claims and
//! scopes the function answers with are the ones the issued token carries. Which trigger
//! VERSION a pool configured decides whether the stage is reached at all —
//! `PreTokenGenerationVersionConfigType.LambdaVersion` is "the user pool trigger version of
//! the request that Amazon Cognito sends to your Lambda function. Higher-numbered versions
//! add fields that support new features" (this service's model) — so the rows below differ
//! along that version: the third version, which is where customising this token arrived, the
//! second, the legacy `PreTokenGeneration` member that asks for the base version, and a pool
//! that configures no such function at all.
//!
//! `GetClientToken.ClientMetadata` is "a map of custom key-value pairs that you can provide as
//! input for any custom workflows that this action triggers. You create custom workflows by
//! assigning Lambda functions to user pool triggers" (this service's model), so what the call
//! assigns reaches the function too, and the row's expectations are read back out of the
//! token.
//!
//! The function is the ASSERTION on the event: its handler computes every claim it asks for
//! FROM the event it was handed — the trigger source, the event version, the account the event
//! names, the app client in its caller context, the scopes of the grant and the metadata the
//! call assigned — so a claim that comes back in the token is a value this `python3.12` code
//! read off the event, not a value this test wrote into the service. Cognito and Lambda run on
//! one engine, as the assembled emulator mounts them. Nothing here asserts a value baked into
//! the service: the pool id, the app client id, the function ARN and the scopes all come back
//! from the state the setup calls created.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::pre_token_generation_overrides::{
    assert_claims, claims, cognito, ok, router, running_function, Expect,
};

/// The Region every request below is signed for, which is the Region the pools live in.
const REGION: &str = "us-east-1";

/// Where Lambda's invocations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The `triggerSource` Amazon Cognito documents for the generation of a machine-to-machine
/// token, which is the stage a client-credentials grant reaches.
const BY_CLIENT_CREDENTIALS: &str = "TokenGeneration_ClientCredentials";

/// A `ClientSecretType`-shaped secret (pattern `^[\w+]+$`, length 24..64) every app client
/// below is created with, so the grant can present the one the client holds.
const CLIENT_SECRET: &str = "m2mtriggersecret000000001";

/// The `ExplicitAuthFlows` value that configures an app client for machine-to-machine
/// authorization: "you must configure the app client with a client secret and enable the
/// ALLOW_CLIENT_TOKEN_AUTH authentication flow" (`GetClientToken` in this service's model).
const CLIENT_TOKEN_AUTH_FLOW: &str = "ALLOW_CLIENT_TOKEN_AUTH";

/// The resource server every scope below belongs to: "each scope must belong to a resource
/// server in your user pool" (`GetClientToken.Scopes`).
const RESOURCE_SERVER: &str = "https://m2m.example.test";

/// The two scope names that resource server defines.
const READ_SCOPE: &str = "orders.read";
const WRITE_SCOPE: &str = "orders.write";

/// What the call assigns as `ClientMetadata`, which the function reads and turns into a claim.
const JOB_METADATA: &str = "nightly-reconciliation";

/// The claims the handler computes from the event, each named for the member it was read off.
const SOURCE_CLAIM: &str = "m2m_source";
const VERSION_CLAIM: &str = "m2m_version";
const SUBJECT_CLAIM: &str = "m2m_event_user";
const CALLER_CLAIM: &str = "m2m_caller";
const SCOPES_CLAIM: &str = "m2m_scopes";
const JOB_CLAIM: &str = "m2m_job";

/// The handler the trigger function runs: it computes every claim it asks for from the event
/// it was handed, and asks the ACCESS token to carry them — plus the scope the call named in
/// its metadata, which is how a row observes `scopesToAdd` reaching the token's own scope
/// claim.
///
/// It imports nothing: every name it uses is the language's own.
const HANDLER_SOURCE: &str = r#"
def lambda_handler(event, context):
    request = event["request"]
    metadata = request.get("clientMetadata") or {}
    computed = {
        "m2m_source": event["triggerSource"],
        "m2m_version": event["version"],
        "m2m_event_user": event["userName"],
        "m2m_caller": event["callerContext"]["clientId"],
        "m2m_scopes": " ".join(request.get("scopes") or []),
    }
    if "job" in metadata:
        computed["m2m_job"] = metadata["job"]
    generation = {"claimsToAddOrOverride": computed}
    if "addScope" in metadata:
        generation["scopesToAdd"] = [metadata["addScope"]]
    event["response"] = {
        "claimsAndScopeOverrideDetails": {"accessTokenGeneration": generation},
    }
    return event
"#;

/// Create the trigger function, wait until Lambda reports it `Active`, and warm it with one
/// direct invocation of an event shaped as this stage's.
///
/// The warm-up is also the proof that the package RUNS and reads the event: its answer carries
/// the claims this handler computed from the event it was handed, so a row that later reads
/// one of them out of a token is reading the return value of code that had already run once.
async fn trigger_function(router: &MultiServiceRouter, name: &str) -> String {
    let arn = running_function(router, name, HANDLER_SOURCE).await;
    let answered = invoke(
        router,
        name,
        &json!({
            "version": "3",
            "triggerSource": BY_CLIENT_CREDENTIALS,
            "userName": "warm-up-client",
            "callerContext": { "clientId": "warm-up-client" },
            "request": { "userAttributes": {}, "scopes": ["warm/up"] },
            "response": {},
        }),
    )
    .await;
    let computed = &answered["response"]["claimsAndScopeOverrideDetails"]["accessTokenGeneration"]
        ["claimsToAddOrOverride"];
    assert_eq!(
        computed[SOURCE_CLAIM],
        json!(BY_CLIENT_CREDENTIALS),
        "the trigger function's own package must run and read the event it was handed, got \
         {answered}"
    );
    arn
}

/// Invoke `name` DIRECTLY once with `event`, and return what it answered.
async fn invoke(router: &MultiServiceRouter, name: &str, event: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("{FUNCTIONS_URI}/{name}/invocations"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::from(event.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let answered: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "the direct invocation must answer 200, got {status} with {answered}"
    );
    answered
}

/// The pool, resource server and machine-to-machine app client one row is served by.
struct Fixture {
    client_id: String,
    /// The two scopes the resource server defines, fully qualified, as the pool minted them.
    read_scope: String,
    write_scope: String,
}

/// Create the pool `name` with `lambda_config`, a resource server defining both scopes, and an
/// app client configured for the client-credentials grant with both of them permitted.
async fn fixture(router: &MultiServiceRouter, name: &str, lambda_config: Value) -> Fixture {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            // The tier a pool that configures a trigger version above the base one runs on.
            "UserPoolTier": "ESSENTIALS",
            "LambdaConfig": lambda_config,
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    ok(
        router,
        "CreateResourceServer",
        &json!({
            "UserPoolId": user_pool_id,
            "Identifier": RESOURCE_SERVER,
            "Name": format!("{name} resource server"),
            "Scopes": [
                { "ScopeName": READ_SCOPE, "ScopeDescription": "reading orders" },
                { "ScopeName": WRITE_SCOPE, "ScopeDescription": "writing orders" },
            ],
        }),
    )
    .await;
    let read_scope = format!("{RESOURCE_SERVER}/{READ_SCOPE}");
    let write_scope = format!("{RESOURCE_SERVER}/{WRITE_SCOPE}");
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{name}-m2m"),
            "ClientSecret": CLIENT_SECRET,
            "ExplicitAuthFlows": [CLIENT_TOKEN_AUTH_FLOW],
            "AllowedOAuthFlows": ["client_credentials"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "AllowedOAuthScopes": [read_scope, write_scope],
        }),
    )
    .await;
    Fixture {
        client_id: client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
            .to_string(),
        read_scope,
        write_scope,
    }
}

/// RULE: the token a client-credentials grant mints is handed to the pool's
/// pre-token-generation function for the stage that minted it, and the claims and scopes that
/// function answers with are the ones the token carries — from the trigger version where
/// customising that token arrived, and from none below it.
#[tokio::test]
async fn a_client_credentials_grant_is_shaped_by_the_pools_pre_token_generation_function() {
    let router = router();
    let function = trigger_function(&router, "m2m-pre-token-generation").await;

    // The rows differ along the trigger version the pool configured, which is what decides
    // whether this generation reaches the function at all.
    // (case, the pool's `LambdaConfig`, whether the function shapes this token)
    let rows: [(&str, Value, bool); 4] = [
        (
            "the trigger version that customises a machine-to-machine token",
            json!({
                "PreTokenGenerationConfig": { "LambdaVersion": "V3_0", "LambdaArn": function },
            }),
            true,
        ),
        (
            "a lower trigger version, whose event does not reach this generation",
            json!({
                "PreTokenGenerationConfig": { "LambdaVersion": "V2_0", "LambdaArn": function },
            }),
            false,
        ),
        (
            "the legacy member alone, which asks for the base trigger version",
            json!({ "PreTokenGeneration": function }),
            false,
        ),
        ("a pool that configures no such function", json!({}), false),
    ];

    for (index, (case, lambda_config, shapes_the_token)) in rows.into_iter().enumerate() {
        let fixture = fixture(&router, &format!("m2m-trigger-{index}"), lambda_config).await;
        let granted = ok(
            &router,
            "GetClientToken",
            &json!({
                "ClientId": fixture.client_id,
                "Secret": CLIENT_SECRET,
                // One of the two scopes the client may authorize, so the scope the function
                // ADDS is observably not one the grant itself authorized.
                "Scopes": [fixture.read_scope],
                "ClientMetadata": { "job": JOB_METADATA, "addScope": fixture.write_scope },
            }),
        )
        .await;
        let access_token = granted["ClientAuthenticationResult"]["AccessToken"]
            .as_str()
            .filter(|token| !token.is_empty())
            .unwrap_or_else(|| panic!("case {case:?}: expected a minted token, got {granted}"));
        let carried = claims(case, "machine-to-machine access", access_token);

        // The claims that identify the token are the service's own, whatever the function
        // answered: it is issued to the app client, so that client is its subject.
        assert_claims(
            case,
            "machine-to-machine access",
            &carried,
            &[
                ("token_use", Expect::Is(json!("access"))),
                ("client_id", Expect::Is(json!(fixture.client_id))),
                ("sub", Expect::Is(json!(fixture.client_id))),
            ],
        );

        let expected = if shapes_the_token {
            vec![
                (SOURCE_CLAIM, Expect::Is(json!(BY_CLIENT_CREDENTIALS))),
                // The major number of the version the pool configured.
                (VERSION_CLAIM, Expect::Is(json!("3"))),
                // The event names the app client the token belongs to, there being no user.
                (SUBJECT_CLAIM, Expect::Is(json!(fixture.client_id))),
                (CALLER_CLAIM, Expect::Is(json!(fixture.client_id))),
                (SCOPES_CLAIM, Expect::Is(json!(fixture.read_scope))),
                (JOB_CLAIM, Expect::Is(json!(JOB_METADATA))),
            ]
        } else {
            vec![
                (SOURCE_CLAIM, Expect::Absent),
                (VERSION_CLAIM, Expect::Absent),
                (SUBJECT_CLAIM, Expect::Absent),
                (CALLER_CLAIM, Expect::Absent),
                (SCOPES_CLAIM, Expect::Absent),
                (JOB_CLAIM, Expect::Absent),
            ]
        };
        assert_claims(case, "machine-to-machine access", &carried, &expected);

        // The scope claim is the grant's own scopes plus the ones the function added, so a
        // generation the function shaped carries the added one and every other carries only
        // what the request asked for.
        let expected_scopes = match shapes_the_token {
            true => format!("{} {}", fixture.read_scope, fixture.write_scope),
            false => fixture.read_scope.clone(),
        };
        let seen = carried["scope"].as_str().unwrap_or_default();
        assert_eq!(
            seen, expected_scopes,
            "case {case:?}: expected the token's scope claim to be {expected_scopes:?}, got \
             {seen:?}"
        );
    }
}

/// RULE: the same stage is reached through the state the grant reads, so a token the function
/// shaped is still one this service RECORDED — the claims it carries authorize nothing the
/// record does not, and the scopes the record holds are the ones the token states.
///
/// Read back through the user-info endpoint's own refusal of a machine-to-machine token: a
/// token issued to an app client names no user, so the claims endpoint refuses it whatever the
/// function added to it.
#[tokio::test]
async fn a_shaped_machine_to_machine_token_is_still_the_app_clients_own() {
    let router = router();
    let function = trigger_function(&router, "m2m-recorded-token").await;
    let fixture = fixture(
        &router,
        "m2m-recorded",
        json!({ "PreTokenGenerationConfig": { "LambdaVersion": "V3_0", "LambdaArn": function } }),
    )
    .await;
    let granted = ok(
        &router,
        "GetClientToken",
        &json!({
            "ClientId": fixture.client_id,
            "Secret": CLIENT_SECRET,
            "Scopes": [fixture.read_scope],
        }),
    )
    .await;
    let access_token = granted["ClientAuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a minted token, got {granted}"))
        .to_string();
    let carried = claims("a shaped token", "machine-to-machine access", &access_token);
    assert_eq!(
        carried[SOURCE_CLAIM],
        json!(BY_CLIENT_CREDENTIALS),
        "expected the shaped token to carry the stage it was minted at, got {carried}"
    );

    // "Must include the scope aws.cognito.signin.user.admin" (`GetUser` in this service's
    // model), which is not a scope a machine-to-machine token carries: the claims the function
    // added do not make it a user's token.
    let (status, payload) = cognito(&router, "GetUser", &json!({ "AccessToken": access_token })).await;
    let code = payload["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        (status, code.as_str(), payload["message"].as_str()),
        (
            400,
            "NotAuthorizedException",
            Some("Access Token does not have required scopes"),
        ),
        "expected a machine-to-machine token to authorize no self-service read, got {status} \
         with {payload}"
    );
}
