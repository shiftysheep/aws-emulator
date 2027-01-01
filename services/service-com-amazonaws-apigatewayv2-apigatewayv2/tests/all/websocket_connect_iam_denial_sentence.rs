// SPDX-License-Identifier: CC0-1.0

//! WHAT a WEBSOCKET opening handshake is TOLD when IAM does not allow its caller to invoke the
//! `$connect` route.
//!
//! The rule these rows assert, one level above the recorded case (one role, one api, one
//! stage):
//!
//! > A `$connect` route whose `AuthorizationType` is `AWS_IAM` authorizes
//! > `execute-api:Invoke` on that route's own `execute-api` resource for the principal the
//! > handshake's credential speaks for, and a caller the policies in force on that principal
//! > do not allow is refused `403` carrying the SENTENCE IAM words an authorization failure
//! > in — `User: {principal} is not authorized to perform: execute-api:Invoke on resource:
//! > {resource} {reason}` — rather than the status's own reason phrase. Its fixed text is
//! > `User: `, ` is not authorized to perform: `, ` on resource: `; its variable parts come
//! > from the request and from the records the decision was taken over: `{principal}` is the
//! > principal that credential names (the assumed-role session ARN with its session name, an
//! > IAM user's own ARN), `{resource}` is the `execute-api` ARN of the route the handshake
//! > addressed — the api, the stage and the route key — with its account masked down to the
//! > last four digits, since a refusal hands the caller no account id it did not already have,
//! > and `{reason}` is the clause naming which of IAM's rules withheld the grant.
//!
//! The rows span what the rule generalises over: WHICH KIND of principal the credential speaks
//! for (an assumed-role session, an IAM user's long-term key), WHICH of IAM's rules withheld
//! the grant (its default deny, and an explicit `Deny` beside a grant of everything), and the
//! api and STAGE the refused route belongs to — each row deploys its own, so the resource the
//! sentence names is read out of the request and the records rather than from a constant. The
//! last row is the control: a principal whose policy DOES reach the route is past this step, so
//! what the table observes is the refusal and not a route that refuses everyone.
//!
//! WHICH credential such a route requires at all, and whether a presented signature verifies,
//! are `websocket_connect_iam_credential.rs`'s and
//! `websocket_connect_signed_handshake.rs`'s questions; what is added here is the SENTENCE the
//! refusal carries.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator_with_engine, mock_integration, REGION};
use crate::websocket_connect_identity_source_socket_answer::{answered_at, Answered};
use crate::websocket_transport_data_plane::dial_loopback;

/// The route key of the route a WebSocket api serves the CONNECTION REQUEST with, which is the
/// only route key an `AWS_IAM` authorization is settable on.
const CONNECT_ROUTE_KEY: &str = "$connect";

/// The IAM action an invoke of a deployed route asks for: AWS publishes the `execute-api`
/// endpoint's invoke permission as `execute-api:Invoke`.
const INVOKE_ACTION: &str = "execute-api:Invoke";

/// The status an `execute-api` endpoint refuses a caller its credential did not admit with.
const FORBIDDEN: u16 = 403;

/// The status and sentence a handshake this step LET THROUGH earns: past the authorization the
/// connection request is sent to the `$connect` route's integration, and the `MOCK` integration
/// every row fronts reaches no backend that could decide the connection, so the gateway answers
/// for a connection request its api's configuration cannot be served from
/// (`websocket_transport_data_plane.rs` owns that rule).
const LET_THROUGH: u16 = 500;
const LET_THROUGH_MESSAGE: &str = "Internal server error";

/// The two clauses IAM closes an authorization failure with, as the refusals below carry them:
/// its DEFAULT deny, which names the action nothing granted, and an explicit `Deny` in one of
/// the principal's own identity-based documents, which is a fact about that document.
const NO_IDENTITY_POLICY_ALLOWS: &str =
    "because no identity-based policy allows the execute-api:Invoke action";
const IDENTITY_POLICY_EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// How long the seeded session lasts: an hour, the token service's own default. No row asserts
/// on it.
const SESSION_SECONDS: i32 = 3_600;

/// The name of the inline policy each seeded principal carries. No row asserts on it.
const POLICY_NAME: &str = "connect-grant";

/// One api of a row, deployed, with the socket its `ApiEndpoint` announces.
struct Deployed {
    api_id: String,
    /// The `host:port` of the api's own socket, read off the announced `ApiEndpoint` rather
    /// than spelled out here, so a row dials the address the service reported.
    authority: String,
}

/// Create a WEBSOCKET api whose `$connect` route declares `AWS_IAM` over a `MOCK` integration,
/// with `stage` and a deployment released to it.
///
/// The route is read back through `GetRoute` before any handshake is sent, so the data plane
/// decides from the record a later caller reads rather than from an echo of the create.
async fn deploy(emulator: &MultiServiceRouter, case: &str, stage: &str) -> Deployed {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": "connect-denial-sentence",
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": "$request.body.action"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi must answer 201, got {created}"
    );
    let api_id = as_str(&created, "apiId");
    let announced = as_str(&created, "apiEndpoint");
    let authority = announced
        .strip_prefix("wss://")
        .unwrap_or_else(|| {
            panic!("case {case:?}: a WEBSOCKET api must announce a wss:// socket, got {announced:?}")
        })
        .to_string();
    let integration_id = mock_integration(emulator, case, &api_id).await;
    let (status, route) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({
            "routeKey": CONNECT_ROUTE_KEY,
            "authorizationType": "AWS_IAM",
            "target": format!("integrations/{integration_id}")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateRoute must answer 201, got {route}"
    );
    let route_id = as_str(&route, "routeId");
    let (status, fetched) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/routes/{route_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRoute must answer 200, got {fetched}"
    );
    assert_eq!(
        as_str(&fetched, "authorizationType"),
        "AWS_IAM",
        "case {case:?}: the stored route must carry the authorization it was created with, got \
         {fetched}"
    );
    let (status, created_stage) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": stage })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateStage must answer 201, got {created_stage}"
    );
    let (status, deployment) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/deployments"),
        Some(json!({ "stageName": stage })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateDeployment must answer 201, got {deployment}"
    );
    Deployed { api_id, authority }
}

/// A SigV4 `Authorization` field presenting `access_key_id`, scoped to the signing name an
/// invoke of a deployed stage is signed under. This emulator verifies no signature, so what
/// each row turns on is WHO the key id names and what that principal may do.
fn presenting(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20261021/{REGION}/execute-api/\
         aws4_request, SignedHeaders=host, Signature=00"
    )
}

/// Write one opening handshake to the api's own announced socket, presenting `access_key_id`,
/// and read what it was answered with off the wire.
async fn handshake(
    case: &str,
    deployed: &Deployed,
    stage: &str,
    access_key_id: &str,
) -> Answered {
    let stream = dial_loopback(case, &deployed.authority)
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the announced socket {:?} must accept a connection, got {error}",
                deployed.authority
            )
        });
    let credential = presenting(access_key_id);
    answered_at(
        case,
        stream,
        &deployed.authority,
        &format!("/{stage}"),
        &[("authorization", credential.as_str())],
    )
    .await
}

/// The account field as a refusal REPORTS it: every digit but the last four replaced by `*`.
fn reported_account() -> String {
    let account = ::engine::emulator_account_id();
    let masked = account.len().saturating_sub(4);
    format!("{}{}", "*".repeat(masked), &account[masked..])
}

/// The ARN the account holds the role `role_name` under.
fn role_arn(role_name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{role_name}",
        ::engine::emulator_account_id()
    )
}

/// The ARN the account holds the user `user_name` under.
fn user_arn(user_name: &str) -> String {
    format!(
        "arn:aws:iam::{}:user/{user_name}",
        ::engine::emulator_account_id()
    )
}

/// The principal ARN an assumed-role session speaks for, which `AssumeRole` reports as its
/// `AssumedRoleUser` — the role and the SESSION NAME behind it.
fn session_arn(role_name: &str, session_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{session_name}",
        ::engine::emulator_account_id()
    )
}

/// One inline policy document carrying `statements`.
fn document(statements: Value) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// Record the ROLE `role_name` with `statements` as its inline identity policy, the way
/// `iam:CreateRole` and `iam:PutRolePolicy` record one — an assumed-role session's permissions
/// are the role's, so this is where the session's own grant lives.
fn given_role(engine: &Arc<engine::InMemoryEngine>, role_name: &str, statements: Option<Value>) {
    let store = iam::service_state(&**engine).expect("the engine carries an IAM store");
    let mut store = store.lock();
    store.roles.insert(
        iam::name_key(role_name),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: role_name.to_string(),
            role_id: sts::role_id(&role_arn(role_name)),
            arn: role_arn(role_name),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    if let Some(statements) = statements {
        store.role_inline_policies.insert(
            iam::name_key(role_name),
            [(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: document(statements),
                },
            )]
            .into_iter()
            .collect(),
        );
    }
}

/// Record the assumed-role session `access_key_id` was minted for, the way `sts:AssumeRole`
/// records one, with the role it speaks for beside it ([`given_role`]).
fn given_session(
    engine: &Arc<engine::InMemoryEngine>,
    role_name: &str,
    session_name: &str,
    access_key_id: &str,
    statements: Option<Value>,
) {
    given_role(engine, role_name, statements);
    let vend = sts::NewSession {
        role_arn: Some(role_arn(role_name)),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: format!("{}:{session_name}", sts::role_id(&role_arn(role_name))),
                account: ::engine::emulator_account_id().to_string(),
                arn: session_arn(role_name, session_name),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the engine carries the token service's store");
    store
        .lock()
        .insert(vend.into_session(access_key_id, SystemTime::now()))
        .expect("the session is recorded");
}

/// Record the IAM USER `access_key_id` belongs to, with `statements` as its inline identity
/// policy — the records `iam:CreateUser`, `iam:CreateAccessKey` and `iam:PutUserPolicy` write.
fn given_user(
    engine: &Arc<engine::InMemoryEngine>,
    user_name: &str,
    access_key_id: &str,
    statements: Option<Value>,
) {
    let minted = ::aws_smithy_types::DateTime::from_secs(0);
    let store = iam::service_state(&**engine).expect("the engine carries an IAM store");
    let mut store = store.lock();
    store.users.insert(
        iam::name_key(user_name),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: user_name.to_string(),
            user_id: format!("AIDA{}", user_name.to_uppercase()),
            arn: user_arn(user_name),
            create_date: minted,
            password_last_used: None,
            permissions_boundary: None,
            tags: None,
        },
    );
    store.access_keys.insert(
        access_key_id.to_string(),
        iam::AccessKeyRecord {
            user_key: iam::name_key(user_name),
            status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
            create_date: minted,
        },
    );
    if let Some(statements) = statements {
        store.user_inline_policies.insert(
            iam::name_key(user_name),
            [(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: document(statements),
                },
            )]
            .into_iter()
            .collect(),
        );
    }
}

/// The `execute-api` resource ARN of one route of `api_id`, as a POLICY statement names it: a
/// WebSocket route is named by its `RouteKey`, so the form after the account field is
/// `{api-id}/{stage}/{route-key}` — with the account itself, which is the ARN the DECISION is
/// taken about.
fn route_arn(api_id: &str, stage: &str, route_key: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{}:{api_id}/{stage}/{route_key}",
        ::engine::emulator_account_id()
    )
}

/// The sentence the endpoint refuses the handshake with: the principal that signed, the action
/// it asked for, the `$connect` route's own ARN as the endpoint REPORTS it — the same ARN with
/// its account masked — and the clause naming which of IAM's rules withheld the grant.
fn denial_sentence(principal: &str, api_id: &str, stage: &str, reason: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {INVOKE_ACTION} on resource: \
         arn:aws:execute-api:{REGION}:{account}:{api_id}/{stage}/{CONNECT_ROUTE_KEY} {reason}",
        account = reported_account(),
    )
}

/// Which principal a row's credential speaks for, and so which spelling the refusal names.
#[derive(Debug, Clone, Copy)]
enum Principal {
    /// An assumed-role session of this role, under this session name.
    Session(&'static str, &'static str),
    /// An IAM user of this account, holding a long-term key.
    User(&'static str),
}

/// What a row's principal may do, as a function of the api and stage it was deployed against —
/// `None` for a principal carrying no identity policy at all.
type Statements = Option<fn(&str, &str) -> Value>;

/// One row: the principal the handshake presents, what it may do, the stage the api is deployed
/// to, and the clause the refusal must close with — `None` for the control row, which this step
/// lets through.
struct Row {
    case: &'static str,
    principal: Principal,
    access_key_id: &'static str,
    statements: Statements,
    stage: &'static str,
    refused_because: Option<&'static str>,
}

#[tokio::test]
async fn an_iam_refused_connection_request_carries_the_iam_authorization_sentence() {
    let rows: &[Row] = &[
        Row {
            case: "a session granted the invoke of another route of the same api",
            principal: Principal::Session("ws-route-only", "ws-caller"),
            access_key_id: "ASIAEXAMPLEROUTEONLY",
            statements: Some(|api_id, stage| {
                json!([{
                    "Effect": "Allow",
                    "Action": INVOKE_ACTION,
                    "Resource": route_arn(api_id, stage, "sendmessage"),
                }])
            }),
            stage: "live",
            refused_because: Some(NO_IDENTITY_POLICY_ALLOWS),
        },
        Row {
            case: "a session granted every invoke and explicitly denied this route",
            principal: Principal::Session("ws-denied-connect", "operator-1"),
            access_key_id: "ASIAEXAMPLEDENYCONNE",
            statements: Some(|api_id, stage| {
                json!([
                    {
                        "Effect": "Allow",
                        "Action": INVOKE_ACTION,
                        "Resource": "*",
                    },
                    {
                        "Effect": "Deny",
                        "Action": INVOKE_ACTION,
                        "Resource": route_arn(api_id, stage, CONNECT_ROUTE_KEY),
                    },
                ])
            }),
            stage: "prod",
            refused_because: Some(IDENTITY_POLICY_EXPLICIT_DENY),
        },
        Row {
            case: "an IAM user's long-term key carrying no policy at all",
            principal: Principal::User("ws-user-without-a-grant"),
            access_key_id: "AKIAEXAMPLENOGRANTED",
            statements: None,
            stage: "beta-2",
            refused_because: Some(NO_IDENTITY_POLICY_ALLOWS),
        },
        Row {
            case: "a session granted the invoke of this very route",
            principal: Principal::Session("ws-connect-granted", "ws-caller"),
            access_key_id: "ASIAEXAMPLEGRANTEDOK",
            statements: Some(|api_id, stage| {
                json!([{
                    "Effect": "Allow",
                    "Action": INVOKE_ACTION,
                    "Resource": route_arn(api_id, stage, CONNECT_ROUTE_KEY),
                }])
            }),
            stage: "live",
            refused_because: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let (emulator, engine) = emulator_with_engine();
        let deployed = deploy(&emulator, case, row.stage).await;
        let statements = row
            .statements
            .map(|statements| statements(&deployed.api_id, row.stage));
        let principal = match row.principal {
            Principal::Session(role_name, session_name) => {
                given_session(
                    &engine,
                    role_name,
                    session_name,
                    row.access_key_id,
                    statements,
                );
                session_arn(role_name, session_name)
            }
            Principal::User(user_name) => {
                given_user(&engine, user_name, row.access_key_id, statements);
                user_arn(user_name)
            }
        };
        let expected = match row.refused_because {
            Some(reason) => (
                FORBIDDEN,
                denial_sentence(&principal, &deployed.api_id, row.stage, reason),
            ),
            None => (LET_THROUGH, LET_THROUGH_MESSAGE.to_string()),
        };
        let answered = handshake(case, &deployed, row.stage, row.access_key_id).await;
        assert_eq!(
            (answered.status, answered.message()),
            (expected.0, Some(expected.1.clone())),
            "case {case:?}: expected the handshake answered {} {:?}, got {} with body {:?}",
            expected.0,
            expected.1,
            answered.status,
            answered.body
        );
    }
}
