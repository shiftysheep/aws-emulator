// SPDX-License-Identifier: CC0-1.0

//! WHO the credentials an identity pool vends speak for, when the login that made the
//! exchange authenticated is a USER POOL's own id token.
//!
//! RULE: `GetCredentialsForIdentity` answers the credentials of an
//! `sts:AssumeRoleWithWebIdentity` session of the role the pool resolves for THAT request,
//! so a request signed with them resolves to that ROLE SESSION:
//! `sts:GetCallerIdentity` answers
//! `arn:<partition>:sts::<account>:assumed-role/<role-name>/CognitoIdentityCredentials`,
//! with `UserId` `<RoleId>:CognitoIdentityCredentials` for the id IAM issued that role and
//! `Account` the role's own account — never the long-term principal of an IAM user. A
//! federated caller, and an API Gateway integration behind it, reads which role was vended
//! off that ARN, which it can do only while the assumed-role segment is there.
//!
//! Four services over ONE engine, each the owning service's own: the user pool whose login
//! makes the exchange an authenticated one is created by `cognito-idp`, the role is written
//! by `iam:CreateRole`, the session is minted by the vend, and it is resolved by
//! `sts:GetCallerIdentity`. All four are this crate's own dependencies, so they are mounted
//! here — on the same `MultiServiceRouter` the production router mounts them on — rather than
//! in the router's test target, whose one binary links every service crate of the workspace.
//! The wire harness — that router and the dispatch, role and caller-identity helpers — is the
//! one the sibling `user_pool_group_role_mapping` suite holds, which drives the same four
//! services.
//!
//! Every call goes over the wire. The vend legs carry no credential scope at all (their
//! model lists no auth scheme); the setup legs and the caller-identity legs carry one, on a
//! router with request authentication off as every suite in this crate runs it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::user_pool_group_role_mapping::{
    caller_identity, created_role, federated_router, rpc, xml_element, Answer, BOOT_STACK_SIZE,
    REGION, SETUP_KEY_ID, VENDED_ROLE_SESSION_NAME,
};

/// The password the pool's user signs in with: Amazon Cognito's default policy asks for
/// eight characters with an uppercase letter, a lowercase letter, a number and a symbol.
const USER_PASSWORD: &str = "Str0ng!pass";

/// One role as `iam:CreateRole` wrote it: its ARN, and the `RoleId` IAM issued it — the id
/// the session's `UserId` has to be built from.
struct SeededRole {
    arn: String,
    role_id: String,
}

/// One row of the table below: a vend request the pool resolves a role for, and the role it
/// has to resolve.
struct Row<'a> {
    /// What this row is, named in every assertion it drives.
    case: &'a str,
    /// The `Logins` the request presents, which is what makes it an authenticated exchange.
    logins: Option<&'a Value>,
    /// The `CustomRoleArn` the request names, if any.
    custom_role_arn: Option<&'a str>,
    /// The name of the role the vended session must stand for.
    role_name: &'a str,
    /// That role, as IAM wrote it.
    role: &'a SeededRole,
}

/// The identity token an Amazon Cognito user pool issues, as the `Logins` entry made under
/// its provider name carries it: the id token of a real sign-in of one of that pool's users,
/// signed with the key the pool publishes at its `jwks.json` — which is what makes it a login
/// OF that provider rather than a value its holder wrote.
///
/// The user is created and signed in through the administrative password flow, so the token
/// comes from `cognito-idp` on this same engine.
fn id_token_of(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
) -> String {
    for (operation, body) in [
        (
            "AdminCreateUser",
            json!({"UserPoolId": user_pool_id, "Username": username}),
        ),
        (
            "AdminSetUserPassword",
            json!({
                "UserPoolId": user_pool_id,
                "Username": username,
                "Password": USER_PASSWORD,
                "Permanent": true,
            }),
        ),
    ] {
        let answer = rpc(
            router,
            runtime,
            Some("cognito-idp"),
            &format!("AWSCognitoIdentityProviderService.{operation}"),
            &body,
        );
        assert_eq!(
            answer.status,
            200,
            "setup: {operation}({username:?}) must succeed, got {} with {:?}",
            answer.status,
            answer.text()
        );
    }
    let signed_in = rpc(
        router,
        runtime,
        Some("cognito-idp"),
        "AWSCognitoIdentityProviderService.AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": {"USERNAME": username, "PASSWORD": USER_PASSWORD},
        }),
    );
    assert_eq!(
        signed_in.status,
        200,
        "setup: AdminInitiateAuth({username:?}) must succeed, got {} with {:?}",
        signed_in.status,
        signed_in.text()
    );
    signed_in.json()["AuthenticationResult"]["IdToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "AdminInitiateAuth reports an IdToken, got {}",
                signed_in.text()
            )
        })
        .to_string()
}

/// `iam:CreateRole` with a trust policy admitting `audience`'s users, read for both the ARN
/// and the `RoleId` IAM issued.
fn create_role(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    role_name: &str,
    audience: &str,
) -> SeededRole {
    let text = created_role(router, runtime, role_name, audience);
    SeededRole {
        arn: xml_element(&text, "Arn"),
        role_id: xml_element(&text, "RoleId"),
    }
}

/// `cognito-idp:CreateUserPool`, answering the user pool's id.
fn create_user_pool(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    pool_name: &str,
) -> String {
    let created = rpc(
        router,
        runtime,
        Some("cognito-idp"),
        "AWSCognitoIdentityProviderService.CreateUserPool",
        &json!({"PoolName": pool_name}),
    );
    assert_eq!(
        created.status,
        200,
        "setup: CreateUserPool({pool_name:?}) must succeed, got {} with {:?}",
        created.status,
        created.text()
    );
    created.json()["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool reports the pool's Id, got {}", created.text()))
        .to_string()
}

/// `cognito-idp:CreateUserPoolClient`, answering the app client's id.
fn create_user_pool_client(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    user_pool_id: &str,
    client_name: &str,
) -> String {
    let created = rpc(
        router,
        runtime,
        Some("cognito-idp"),
        "AWSCognitoIdentityProviderService.CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": client_name,
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside
            // any other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    );
    assert_eq!(
        created.status,
        200,
        "setup: CreateUserPoolClient({client_name:?}) must succeed, got {} with {:?}",
        created.status,
        created.text()
    );
    created.json()["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "CreateUserPoolClient reports the client's ClientId, got {}",
                created.text()
            )
        })
        .to_string()
}

/// `cognito-identity:CreateIdentityPool` for a pool that accepts both flows: unauthenticated
/// identities, and logins of the user pool `provider_name` names.
fn create_identity_pool(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    pool_name: &str,
    provider_name: &str,
    client_id: &str,
) -> String {
    let created = rpc(
        router,
        runtime,
        Some("cognito-identity"),
        "AWSCognitoIdentityService.CreateIdentityPool",
        &json!({
            "IdentityPoolName": pool_name,
            "AllowUnauthenticatedIdentities": true,
            "CognitoIdentityProviders": [
                {"ProviderName": provider_name, "ClientId": client_id},
            ],
        }),
    );
    assert_eq!(
        created.status,
        200,
        "setup: CreateIdentityPool({pool_name:?}) must succeed, got {} with {:?}",
        created.status,
        created.text()
    );
    created.json()["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "CreateIdentityPool reports an IdentityPoolId, got {}",
                created.text()
            )
        })
        .to_string()
}

/// `cognito-identity:SetIdentityPoolRoles`: the pool's two roles, plus a mapping rule over
/// `provider_name` naming a third — the set of roles a `CustomRoleArn` can be drawn from.
fn set_identity_pool_roles(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    pool_id: &str,
    authenticated: &str,
    unauthenticated: &str,
    provider_name: &str,
    mapped: &str,
) {
    let configured = rpc(
        router,
        runtime,
        Some("cognito-identity"),
        "AWSCognitoIdentityService.SetIdentityPoolRoles",
        &json!({
            "IdentityPoolId": pool_id,
            "Roles": {"authenticated": authenticated, "unauthenticated": unauthenticated},
            "RoleMappings": {
                provider_name: {
                    "Type": "Rules",
                    // A token whose claims match no rule falls to the pool's own
                    // authenticated role, which is the role the flow resolves for an
                    // authenticated exchange — so what the rows below vary is the flow and
                    // the `CustomRoleArn`, not whether a rule happened to match.
                    "AmbiguousRoleResolution": "AuthenticatedRole",
                    "RulesConfiguration": {"Rules": [{
                        "Claim": "custom:tier",
                        "MatchType": "Equals",
                        "Value": "gold",
                        "RoleARN": mapped,
                    }]},
                },
            },
        }),
    );
    assert_eq!(
        configured.status,
        200,
        "setup: SetIdentityPoolRoles must succeed, got {} with {:?}",
        configured.status,
        configured.text()
    );
}

/// An unsigned `GetId`, answering the identity it minted.
fn get_id(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    pool_id: &str,
    logins: Option<&Value>,
) -> String {
    let mut request = json!({"IdentityPoolId": pool_id});
    if let Some(logins) = logins {
        request["Logins"] = logins.clone();
    }
    let minted = rpc(
        router,
        runtime,
        None,
        "AWSCognitoIdentityService.GetId",
        &request,
    );
    assert_eq!(
        minted.status,
        200,
        "an unsigned GetId must be served, got {} with {:?}",
        minted.status,
        minted.text()
    );
    minted.json()["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("GetId reports an IdentityId, got {}", minted.text()))
        .to_string()
}

/// An unsigned `GetCredentialsForIdentity`.
fn vend(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    identity_id: &str,
    logins: Option<&Value>,
    custom_role_arn: Option<&str>,
) -> Answer {
    let mut request = json!({"IdentityId": identity_id});
    if let Some(logins) = logins {
        request["Logins"] = logins.clone();
    }
    if let Some(custom_role_arn) = custom_role_arn {
        request["CustomRoleArn"] = json!(custom_role_arn);
    }
    rpc(
        router,
        runtime,
        None,
        "AWSCognitoIdentityService.GetCredentialsForIdentity",
        &request,
    )
}

/// The role name a federated caller reads off a caller ARN, the way such a caller reads it:
/// the segment between `:assumed-role/` and the role session name. `None` when the ARN
/// carries no assumed-role segment at all, which is the shape no federated caller can
/// identify its session from.
fn assumed_role_name(arn: &str) -> Option<&str> {
    arn.split_once(":assumed-role/")
        .map(|(_, session)| session.split_once('/').map_or(session, |(role, _)| role))
}

#[test]
fn a_vended_session_resolves_to_its_assumed_role_caller() {
    std::thread::Builder::new()
        .name("cognito-vended-session-caller".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let router = federated_router(&engine);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("a current-thread runtime");

            // The user pool whose logins make an exchange an authenticated one, named the
            // way `Logins` names one.
            let user_pool_id = create_user_pool(&router, &runtime, "federated-callers");
            let client_id =
                create_user_pool_client(&router, &runtime, &user_pool_id, "federated-app");
            let provider_name = format!("cognito-idp.{REGION}.amazonaws.com/{user_pool_id}");
            let pool_id = create_identity_pool(
                &router,
                &runtime,
                "federated-callers",
                &provider_name,
                &client_id,
            );

            // Three roles the pool can vend a session of, their names differing in form —
            // IAM's `RoleName` admits word characters, `.`, `-`, `@`, `=`, `,` and `+` —
            // so a caller parsing the role out of its ARN is read on more than one shape.
            let unauthenticated = create_role(&router, &runtime, "fed-unauth", &pool_id);
            let authenticated = create_role(&router, &runtime, "Fed_Auth.Role-2", &pool_id);
            let mapped = create_role(&router, &runtime, "fed.mapped@role-3", &pool_id);
            set_identity_pool_roles(
                &router,
                &runtime,
                &pool_id,
                &authenticated.arn,
                &unauthenticated.arn,
                &provider_name,
                &mapped.arn,
            );

            // The `Logins` entry the authenticated rows present: the identity token that
            // user pool issued to one of its own users, under the user pool's own provider
            // name — the compact JWS that pool signed, which is what a login of a user pool
            // is.
            let provider = provider_name.clone();
            let login = json!({
                provider: id_token_of(
                    &router,
                    &runtime,
                    &user_pool_id,
                    &client_id,
                    "a-user-of-the-pool",
                )
            });
            // The rows differ along what the rule generalises over: which role the pool
            // resolves for the request — the flow it is in, and whether it names a
            // `CustomRoleArn` among the roles the pool holds — and the form of that role's
            // name.
            let rows = vec![
                Row {
                    case: "no login: a session of the pool's unauthenticated role",
                    logins: None,
                    custom_role_arn: None,
                    role_name: "fed-unauth",
                    role: &unauthenticated,
                },
                Row {
                    case: "a user-pool login: a session of the pool's authenticated role",
                    logins: Some(&login),
                    custom_role_arn: None,
                    role_name: "Fed_Auth.Role-2",
                    role: &authenticated,
                },
                Row {
                    case: "a CustomRoleArn a mapping rule names: a session of THAT role",
                    logins: Some(&login),
                    custom_role_arn: Some(mapped.arn.as_str()),
                    role_name: "fed.mapped@role-3",
                    role: &mapped,
                },
            ];

            for Row {
                case,
                logins,
                custom_role_arn,
                role_name,
                role,
            } in rows
            {
                let identity_id = get_id(&router, &runtime, &pool_id, logins);
                let vended = vend(&router, &runtime, &identity_id, logins, custom_role_arn);
                assert_eq!(
                    vended.status,
                    200,
                    "case {case:?}: the vend must be served, got {} with {:?}",
                    vended.status,
                    vended.text()
                );
                let access_key_id = vended.json()["Credentials"]["AccessKeyId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !access_key_id.is_empty(),
                    "case {case:?}: the vend must carry an AccessKeyId, got {:?}",
                    vended.text()
                );

                let answered = caller_identity(&router, &runtime, &access_key_id);
                assert_eq!(
                    answered.status,
                    200,
                    "case {case:?}: GetCallerIdentity under the vended credential must \
                     answer 200, got {} with {:?}",
                    answered.status,
                    answered.text()
                );
                let body = answered.text();
                let arn = xml_element(&body, "Arn");
                let expected = format!(
                    "arn:aws:sts::{}:assumed-role/{role_name}/{VENDED_ROLE_SESSION_NAME}",
                    engine::emulator_account_id()
                );
                assert_eq!(
                    arn, expected,
                    "case {case:?}: expected the caller ARN {expected}, got {arn}"
                );
                // What a federated caller does with that ARN: read the role off it.
                assert_eq!(
                    assumed_role_name(&arn),
                    Some(role_name),
                    "case {case:?}: a caller reading the vended role off the ARN expected \
                     {role_name}, got {arn}"
                );
                let user_id = xml_element(&body, "UserId");
                assert_eq!(
                    user_id,
                    format!("{}:{VENDED_ROLE_SESSION_NAME}", role.role_id),
                    "case {case:?}: the session's UserId is the role's own id and the \
                     session name, got {user_id}"
                );
                assert_eq!(
                    xml_element(&body, "Account"),
                    engine::emulator_account_id(),
                    "case {case:?}: the session belongs to the role's account, got {body}"
                );
            }

            // The contrast that makes the rule a rule about the VEND: a long-term key of
            // the same account resolves to a user principal, which carries no assumed-role
            // segment, so an ARN that does is one the vend produced.
            let ambient = caller_identity(&router, &runtime, SETUP_KEY_ID);
            assert_eq!(
                ambient.status,
                200,
                "GetCallerIdentity under a long-term key must answer 200, got {} with {:?}",
                ambient.status,
                ambient.text()
            );
            let ambient_arn = xml_element(&ambient.text(), "Arn");
            assert_eq!(
                assumed_role_name(&ambient_arn),
                None,
                "a long-term key names no role session, got {ambient_arn}"
            );
        })
        .expect("spawn the vended-session caller thread")
        .join()
        .expect("a vended session must resolve to its assumed-role caller");
}
