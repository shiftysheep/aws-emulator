// SPDX-License-Identifier: CC0-1.0

//! WHICH trusted issuer of a `JWT` authorizer a presented token is judged under, when that
//! issuer is an identity provider THIS EMULATOR itself serves.
//!
//! `JwtIssuerInput$issuer` is "the OpenID Connect (OIDC) issuer URL ... It must exactly match the
//! `iss` claim of the token", and a declaration therefore names a PROVIDER rather than a string.
//! A provider this emulator serves answers at every address this emulator is reached at, so one
//! provider has more than one name: the form AWS's own documentation gives it, which a relying
//! party composes from the Region and the provider's id; an address of this emulator a client
//! dialled it at; and the one `iss` it mints its tokens under, which is the discovery root a
//! verifier reads its key set from.
//!
//! THE RULE THE ROWS ASSERT, one level above the recorded case:
//!
//! > A `JWT` authorizer trusts the identity PROVIDER its declared issuer names: where that
//! > provider is one this emulator serves, every name under which the provider publishes its
//! > OpenID Connect documents names it, so a declaration spelling the provider one way admits a
//! > token whose `iss` spells it another — and a value that names some OTHER provider, or no
//! > provider of this emulator at all, is trusted by neither spelling. Past that clause the
//! > declaration decides the call as it always does: a token meeting the matched issuer's claim
//! > rules is served the method's integration, one failing a claim rule is the authorizer's
//! > `403` `{"Message":"Access Denied"}`, and a request presenting nothing at the identity
//! > source authorized nobody: `401` `{"message":"Unauthorized"}`.
//!
//! The pool here is created through an ADDRESS OF THIS EMULATOR, as a client configured with an
//! endpoint of this process reaches it, so the issuer it mints its tokens under is that address
//! and differs from the provider name AWS documents — which the suite asserts before it declares
//! a single gate, because the two spellings being one value is exactly what would make these rows
//! say nothing.
//!
//! The rows span what the rule generalises over: HOW the gate spells the provider (the minted
//! `iss`, the documented provider name, that name with the trailing slash that names the same
//! base URI, and another address of this emulator), WHICH provider it spells (this pool,
//! another pool of this emulator, a pool of another Region and a pool this emulator holds
//! none of) and WHAT the matched issuer's own claim rule then makes of the token.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, authorization, dispatch, emulator, parts_of, REGION, TOKEN_HEADER,
};

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// An address of THIS emulator, as a client configured with an endpoint of this process reaches
/// it: a host-shaped authority naming no AWS service, which is what an operator binds the
/// emulator at and the only address such a client resolves.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// A second address of this same process, which the provider answers at just as well: the rows
/// use it for a gate configured from an address other than the one the pool was created through.
const OTHER_EMULATOR_ENDPOINT: &str = "localhost:9297";

/// The algorithm a user pool of this emulator signs its identity tokens under, which is what the
/// gates below accept.
const POOL_ALGORITHM: &str = "RS256";

/// The claim an Amazon Cognito token names its KIND in: an identity token carries `id` and an
/// access token `access`, so a rule over it is a claim rule the presented token meets or fails.
const TOKEN_USE_CLAIM: &str = "token_use";

/// The password the user below is given, which meets the pool's default password policy.
const PASSWORD: &str = "Str0ng-Passw0rd!";

/// The `401` a request that authorized nobody earns, and the sentence it carries.
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The `403` the authorizer refuses a call with, and the sentence it carries under the
/// IAM-shaped `Message` member an `ACCESS_DENIED` refusal states its sentence under.
const DENIED: u16 = 403;
const DENIED_MESSAGE: &str = "Access Denied";

/// One awsJson1_1 call to the user pools service, addressed at `host`, which must succeed.
///
/// The host matters: a pool records the address of this emulator the request that created it
/// reached, and publishes its documents — and so mints its tokens' `iss` — under that address.
async fn cognito(
    router: &MultiServiceRouter,
    host: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let target = format!("AWSCognitoIdentityProviderService.{operation}");
    let answer = dispatch(
        router,
        "POST",
        host,
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &target),
            ("authorization", &authorization("cognito-idp")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "setup: cognito-idp {operation} must answer 200, got {}",
        answer.summary()
    );
    answer.body
}

/// What the gate owes the row's request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The gate admitted the request and the `MOCK` integration answered it.
    Served,
    /// The authorizer refuses the call: `403` under the `Message` member.
    Denied,
    /// Nothing the authorizer could accept was presented, or nothing it trusts signed what was:
    /// `401` under the `message` member.
    Unauthorized,
}

/// One gate of the api: how it spells the provider it trusts, the value its claim rule accepts,
/// and what the pool's own identity token presented at it earns.
struct Gate {
    case: &'static str,
    path_part: &'static str,
    issuer: String,
    accepted_use: &'static str,
    expected: Expected,
}

/// The body the `MOCK` integration behind a gate answers: the route it stands for and the `sub`
/// of the token the authorizer accepted, which is how a row observes that the gate let the
/// request THROUGH.
fn served_template(route: &str) -> String {
    format!("{{\"route\":\"{route}\",\"sub\":\"$context.authorizer.claims.sub\"}}")
}

/// A `JWT` authorizer trusting `issuer` for `audience`, accepting the pool's algorithm and
/// requiring the token's kind to be `accepted_use`.
fn jwt_authorizer(path_part: &str, issuer: &str, audience: &str, accepted_use: &str) -> Value {
    json!({
        "name": format!("{path_part}-gate"),
        "type": "JWT",
        // "For a JWT authorizer, this is required and must be a single request-header mapping
        // expression" (`Authorizer$identitySource`).
        "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
        "jwtConfiguration": {
            "issuers": [{
                "issuer": issuer,
                "audiences": [audience],
                "additionalClaims": [{
                    "claimName": TOKEN_USE_CLAIM,
                    // The one value `JwtClaimFormat` accepts.
                    "format": "SINGLE_STRING",
                    "required": true,
                    "expectedValues": [accepted_use],
                }],
            }],
            "defaultAlgorithms": [POOL_ALGORITHM],
        },
    })
}

/// One `JWT`-gated `MOCK` method under the api's root, answering the route it stands for and the
/// claims the authorizer published.
async fn gated_resource(router: &MultiServiceRouter, api: &str, root: &str, gate: &Gate, audience: &str) {
    let created = apigw(
        router,
        &format!("CreateAuthorizer({})", gate.path_part),
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(jwt_authorizer(
            gate.path_part,
            &gate.issuer,
            audience,
            gate.accepted_use,
        )),
        201,
    )
    .await;
    let authorizer_id = as_str("CreateAuthorizer", &created, "id");
    let resource = apigw(
        router,
        &format!("CreateResource({})", gate.path_part),
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": gate.path_part })),
        201,
    )
    .await;
    let resource_id = as_str("CreateResource", &resource, "id");
    apigw(
        router,
        &format!("PutMethod({})", gate.path_part),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET"),
        Some(json!({ "authorizationType": "JWT", "authorizerId": authorizer_id })),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutIntegration({})", gate.path_part),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": "{\"statusCode\": 200}" }
        })),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutMethodResponse({})", gate.path_part),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutIntegrationResponse({})", gate.path_part),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration/responses/200"),
        Some(json!({
            "responseTemplates": { "application/json": served_template(gate.path_part) }
        })),
        201,
    )
    .await;
}

#[tokio::test]
async fn a_jwt_gate_trusts_every_name_of_a_provider_this_emulator_serves() {
    let (router, _engine) = emulator();

    // 1. The provider: a pool created through an ADDRESS OF THIS EMULATOR, so the issuer it
    //    mints its tokens under is that address and not the provider name AWS documents.
    let created = cognito(
        &router,
        EMULATOR_ENDPOINT,
        "CreateUserPool",
        &json!({ "PoolName": "jwt-issuer-name-pool" }),
    )
    .await;
    let pool_id = as_str("CreateUserPool", &created["UserPool"], "Id");
    let client = cognito(
        &router,
        EMULATOR_ENDPOINT,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": pool_id,
            "ClientName": "jwt-issuer-name-client",
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside any
            // other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"]
        }),
    )
    .await;
    let client_id = as_str("CreateUserPoolClient", &client["UserPoolClient"], "ClientId");
    cognito(
        &router,
        EMULATOR_ENDPOINT,
        "AdminCreateUser",
        &json!({ "UserPoolId": pool_id, "Username": "jwt-issuer-name-user" }),
    )
    .await;
    cognito(
        &router,
        EMULATOR_ENDPOINT,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": pool_id,
            "Username": "jwt-issuer-name-user",
            "Password": PASSWORD,
            "Permanent": true
        }),
    )
    .await;
    let signed_in = cognito(
        &router,
        EMULATOR_ENDPOINT,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": "jwt-issuer-name-user", "PASSWORD": PASSWORD }
        }),
    )
    .await;
    let id_token = as_str(
        "AdminInitiateAuth",
        &signed_in["AuthenticationResult"],
        "IdToken",
    );
    let (header, claims) = parts_of(&id_token);
    let minted = as_str("the pool's identity token", &claims, "iss");
    let sub = as_str("the pool's identity token", &claims, "sub");
    assert_eq!(
        header.get("alg").and_then(Value::as_str),
        Some(POOL_ALGORITHM),
        "the pool signs its identity tokens under the algorithm the gates accept, got {header}"
    );
    assert_eq!(
        claims.get(TOKEN_USE_CLAIM).and_then(Value::as_str),
        Some("id"),
        "the pool's identity token names its kind, got {claims}"
    );
    // The provider name AWS's own documentation gives this pool:
    // `https://cognito-idp.<region>.amazonaws.com/<UserPoolId>` (Amazon Cognito Developer Guide,
    // "Verifying a JSON web token"), which is what a relying party composes with no record of the
    // pool in hand.
    let documented = format!("https://cognito-idp.{REGION}.amazonaws.com/{pool_id}");
    assert_ne!(
        minted, documented,
        "this suite says nothing unless the provider really has two names here: the pool was \
         created through {EMULATOR_ENDPOINT} and mints {minted:?}, the documented name is \
         {documented:?}"
    );

    // A SECOND pool of this emulator, which answers at these same addresses and is a different
    // provider all the same.
    let other = cognito(
        &router,
        EMULATOR_ENDPOINT,
        "CreateUserPool",
        &json!({ "PoolName": "jwt-issuer-name-other-pool" }),
    )
    .await;
    let other_pool_id = as_str("CreateUserPool", &other["UserPool"], "Id");

    // 2. One gate per spelling, all behind one api, deployed to one stage.
    let gates = vec![
        Gate {
            case: "the issuer the provider mints its tokens under",
            path_part: "minted",
            issuer: minted.clone(),
            accepted_use: "id",
            expected: Expected::Served,
        },
        Gate {
            case: "the provider name AWS's documentation gives it",
            path_part: "documented",
            issuer: documented.clone(),
            accepted_use: "id",
            expected: Expected::Served,
        },
        Gate {
            case: "that provider name with the trailing slash of the same base URI",
            path_part: "slashed",
            issuer: format!("{documented}/"),
            accepted_use: "id",
            expected: Expected::Served,
        },
        Gate {
            case: "another address of this emulator the provider answers at",
            path_part: "dialled",
            issuer: format!("https://{OTHER_EMULATOR_ENDPOINT}/{pool_id}"),
            accepted_use: "id",
            expected: Expected::Served,
        },
        Gate {
            case: "the documented provider name, whose claim rule the token fails",
            path_part: "claimrule",
            issuer: documented.clone(),
            accepted_use: "access",
            expected: Expected::Denied,
        },
        Gate {
            case: "another pool of this emulator, by its documented provider name",
            path_part: "otherpool",
            issuer: format!("https://cognito-idp.{REGION}.amazonaws.com/{other_pool_id}"),
            accepted_use: "id",
            expected: Expected::Unauthorized,
        },
        Gate {
            case: "this pool's id under another Region's provider name",
            path_part: "otherregion",
            issuer: format!("https://cognito-idp.eu-west-1.amazonaws.com/{pool_id}"),
            accepted_use: "id",
            expected: Expected::Unauthorized,
        },
        Gate {
            case: "a provider name of a pool this emulator holds none of",
            path_part: "unheldpool",
            issuer: format!("https://cognito-idp.{REGION}.amazonaws.com/{REGION}_0000000000"),
            accepted_use: "id",
            expected: Expected::Unauthorized,
        },
    ];

    let api = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({
            "name": "jwt-issuer-name-api",
            "endpointConfiguration": { "types": ["REGIONAL"] }
        })),
        201,
    )
    .await;
    let api_id = as_str("CreateRestApi", &api, "id");
    let root = as_str("CreateRestApi", &api, "rootResourceId");
    for gate in &gates {
        gated_resource(&router, &api_id, &root, gate, &client_id).await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // 3. The same identity token at every gate.
    let invoke_host = format!("{api_id}.execute-api.{REGION}.amazonaws.com");
    for gate in &gates {
        let presented = format!("Bearer {id_token}");
        let answer = dispatch(
            &router,
            "GET",
            &invoke_host,
            &format!("/{STAGE}/{}", gate.path_part),
            &[(TOKEN_HEADER, presented.as_str())],
            Bytes::new(),
        )
        .await;
        match gate.expected {
            Expected::Served => {
                assert_eq!(
                    (answer.status, answer.member("route"), answer.member("sub")),
                    (200, gate.path_part.to_string(), sub.clone()),
                    "case {:?}: expected the integration of {:?} to answer 200 for {sub:?}, got {}",
                    gate.case,
                    gate.path_part,
                    answer.summary()
                );
            }
            Expected::Denied => {
                assert_eq!(
                    (answer.status, answer.member("Message")),
                    (DENIED, DENIED_MESSAGE.to_string()),
                    "case {:?}: expected {DENIED} {DENIED_MESSAGE:?}, got {}",
                    gate.case,
                    answer.summary()
                );
            }
            Expected::Unauthorized => {
                assert_eq!(
                    (answer.status, answer.member("message")),
                    (UNAUTHORIZED, UNAUTHORIZED_MESSAGE.to_string()),
                    "case {:?}: expected {UNAUTHORIZED} {UNAUTHORIZED_MESSAGE:?}, got {}",
                    gate.case,
                    answer.summary()
                );
            }
        }
    }

    // 4. And a request presenting nothing at the identity source authorized nobody, at the gate
    //    configured from the documented provider name.
    let answer = dispatch(
        &router,
        "GET",
        &invoke_host,
        &format!("/{STAGE}/documented"),
        &[],
        Bytes::new(),
    )
    .await;
    assert_eq!(
        (answer.status, answer.member("message")),
        (UNAUTHORIZED, UNAUTHORIZED_MESSAGE.to_string()),
        "case \"no token at all\": expected {UNAUTHORIZED} {UNAUTHORIZED_MESSAGE:?}, got {}",
        answer.summary()
    );
}
