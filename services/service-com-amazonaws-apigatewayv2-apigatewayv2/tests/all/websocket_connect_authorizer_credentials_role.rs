// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL a `REQUEST` (Lambda) authorizer in front of a WEBSOCKET api's `$connect`
//! route is invoked under: a session of the role its `AuthorizerCredentialsArn` names.
//!
//! The rule these cases assert, one level above the HTTP api the same member was recorded on:
//!
//! > **"Specifies the required credentials as an IAM role for API Gateway to invoke the
//! > authorizer. To specify an IAM role for API Gateway to assume, use the role's Amazon
//! > Resource Name (ARN) … Supported only for REQUEST authorizers"
//! > (`smithy_query(query="doc",shape="Authorizer",member="AuthorizerCredentialsArn")`) — so the
//! > invocation of a `REQUEST` authorizer's function is made as a SESSION of that role whichever
//! > PROTOCOL's route the authorizer fronts, and that session exists only where the role's own
//! > trust policy lets the API Gateway service principal perform `sts:AssumeRole`, with AWS
//! > Lambda then judging the invocation on the policies in force on the role. An authorizer
//! > whose role the gateway cannot assume, or whose role may not invoke the function, reaches no
//! > decision at all: the opening handshake is answered the gateway's own `500`
//! > `{"message":"Internal server error"}` and is never silently admitted, while an authorizer
//! > naming no role — or one this emulator holds no record of — is invoked as the gateway itself
//! > and decides the connection request as before.**
//!
//! The member is qualified by the AUTHORIZER TYPE and by nothing else, which is why this suite
//! exists beside `http_api_authorizer_credentials_role.rs`: that one drives the rule on an HTTP
//! api's route, this one on the `$connect` route of a WEBSOCKET api, over the api's own announced
//! socket as a client reaches it. The two members that are an HTTP api's alone
//! (`EnableSimpleResponses`, `AuthorizerPayloadFormatVersion`) are not asserted here.
//!
//! Nothing below is a value this emulator fills in: every role is the record `iam:CreateRole`
//! and `iam:PutRolePolicy` wrote, the decision is the answer of a function AWS Lambda holds and
//! runs, and the connection request is served by that same function — which is why this service,
//! AWS Lambda, IAM and the token service are mounted on ONE engine. The authorizer's function
//! ALWAYS authorizes what it is asked about, so a refused row is a row whose invocation was
//! never made rather than one the function decided.
//!
//! The rows span what the rule generalises over: whether the authorizer names a credentials role
//! at all, whether this emulator's IAM holds the one it names, which service principal that
//! role's trust policy admits, the effect it states, the wildcard the assume action may be named
//! under, and whether the role's own identity policy allows the invocation of the function.
//!
//! The second case walks the SAME rule along time rather than across configurations: every
//! connection request resolves the role from what the api's record of its authorizer says AT THAT
//! CALL, so a standing api whose authorizer is re-pointed at a role the gateway may assume
//! admits the next handshake and one re-pointed at a role it may not refuses it.
//!
//! What this suite does NOT own: the identity-source precondition in front of the invocation and
//! the statuses each kind of STATED decision earns
//! (`websocket_connect_authorizer_handshake_answer.rs`, `websocket_lambda_routes.rs`), and the
//! handshake's own stage-resolution statuses (`websocket_transport_data_plane.rs`).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::http_api_authorizer_credentials_role::{
    authorizer_uri, credentials_arn, emulator, given_execution_role, started, Credentials,
    ASSUMABLE, ASSUME_ROLE_ACTION, GATEWAY_PRINCIPAL, INVOKE_FUNCTION_ACTION, OTHER_LAMBDA_ACTION,
};
use crate::http_api_backend_dispatch::{control, given_function};
use crate::websocket_connect_identity_source_socket_answer::{
    answered_at, Answered, SWITCHING_PROTOCOLS,
};
use crate::websocket_transport_data_plane::{dial_loopback, ACTION_SELECTION_EXPRESSION};

/// The stage every case deploys and offers its handshake on.
const STAGE: &str = "prod";

/// The authorizer's one identity source — "the identity source can be headers, query string
/// parameters, stage variables, and context parameters" (`Authorizer$IdentitySource`) — and the
/// value every handshake below presents for it, so no case is refused by the precondition in
/// front of the invocation.
const IDENTITY_SOURCE: &str = "route.request.querystring.token";
const TOKEN: &str = "presented";

/// The status and sentence the gateway answers a connection request it could obtain no decision
/// for: the `500` a fault of the api's configuration earns rather than anything the client sent.
const NO_DECISION: u16 = 500;
const NO_DECISION_MESSAGE: &str = "Internal server error";

/// How long a case keeps offering a handshake that owes an answer other than the gateway's own
/// `500`, and how often it looks. Generous on purpose: the wait is for a DECISION, a condition,
/// and nothing here asserts on the clock.
const DECISION_WAIT: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// ONE function in BOTH roles a case needs — the `$connect` route's `REQUEST` authorizer and
/// that route's own `AWS_PROXY` integration — told apart by the member an authorizer event
/// carries and a connection-request event does not (`methodArn`, the ARN the decision is about).
/// As the authorizer it ALWAYS authorizes, so a refused case is one whose invocation never
/// happened.
const GATE_AND_BACKEND: &str = r#"def lambda_handler(event, context):
    if "methodArn" in event:
        return {"isAuthorized": True}
    return {"statusCode": 200}
"#;

/// One row: what the `$connect` route's authorizer names for `AuthorizerCredentialsArn`, and
/// whether a decision is reached for it at all.
struct Row {
    case: &'static str,
    credentials: Credentials,
    decides: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a role trusting this gateway with the assume, allowed to invoke the function",
        credentials: ASSUMABLE,
        decides: true,
    },
    Row {
        case: "a role trusting only another service's principal",
        credentials: Credentials::Held {
            effect: "Allow",
            action: ASSUME_ROLE_ACTION,
            principal: "lambda.amazonaws.com",
            allows: INVOKE_FUNCTION_ACTION,
        },
        decides: false,
    },
    Row {
        case: "a role explicitly denying this gateway the assume",
        credentials: Credentials::Held {
            effect: "Deny",
            action: ASSUME_ROLE_ACTION,
            principal: GATEWAY_PRINCIPAL,
            allows: INVOKE_FUNCTION_ACTION,
        },
        decides: false,
    },
    Row {
        case: "the same grant written under a service wildcard for the action",
        credentials: Credentials::Held {
            effect: "Allow",
            action: "sts:*",
            principal: GATEWAY_PRINCIPAL,
            allows: INVOKE_FUNCTION_ACTION,
        },
        decides: true,
    },
    Row {
        case: "an assumable role whose own policies allow another action of Lambda, not the \
               invocation",
        credentials: Credentials::Held {
            effect: "Allow",
            action: ASSUME_ROLE_ACTION,
            principal: GATEWAY_PRINCIPAL,
            allows: OTHER_LAMBDA_ACTION,
        },
        decides: false,
    },
    Row {
        case: "a role ARN this account's IAM holds no role under, about which nothing can be \
               shown",
        credentials: Credentials::Unheld,
        decides: true,
    },
    Row {
        case: "an authorizer naming no credentials role at all",
        credentials: Credentials::Absent,
        decides: true,
    },
];

/// One control-plane call of this service that must be served, answering the document it wrote.
async fn created(
    emulator: &MultiServiceRouter,
    case: &str,
    operation: &str,
    uri: &str,
    body: Value,
) -> Value {
    let (status, answered) = control(emulator, "POST", uri, Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: {operation} answered {status} {answered}"
    );
    answered
}

/// The member `name` of a document, as text.
fn text(document: &Value, name: &str) -> String {
    document
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A WEBSOCKET api whose `$connect` route is fronted by a `REQUEST` authorizer naming
/// `credentials`, with that route's own `AWS_PROXY` integration over the same function, deployed
/// to one stage.
///
/// Answers `(ApiId, the authority of the socket its ApiEndpoint announces, AuthorizerId)`.
async fn deployed(
    emulator: &MultiServiceRouter,
    case: &str,
    function_arn: &str,
    credentials: Option<&str>,
) -> (String, String, String) {
    let api = created(
        emulator,
        case,
        "CreateApi",
        "/v2/apis",
        json!({
            "name": "connect-credentials-role",
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": ACTION_SELECTION_EXPRESSION
        }),
    )
    .await;
    let api_id = text(&api, "apiId");
    let announced = text(&api, "apiEndpoint");
    let authority = announced
        .strip_prefix("wss://")
        .unwrap_or_else(|| {
            panic!("case {case:?}: a WEBSOCKET api must announce a wss:// socket, got {announced:?}")
        })
        .to_string();

    let mut request = json!({
        "name": "connect-gate",
        "authorizerType": "REQUEST",
        "authorizerUri": authorizer_uri(function_arn),
        "identitySource": [IDENTITY_SOURCE],
        // No caching, so every handshake of a case is decided by its own invocation.
        "authorizerResultTtlInSeconds": 0
    });
    if let Some(credentials) = credentials {
        request["authorizerCredentialsArn"] = json!(credentials);
    }
    let authorizer = created(
        emulator,
        case,
        "CreateAuthorizer",
        &format!("/v2/apis/{api_id}/authorizers"),
        request,
    )
    .await;
    let authorizer_id = text(&authorizer, "authorizerId");
    assert_reported_credentials(emulator, case, &api_id, &authorizer_id, credentials).await;

    let integration = created(
        emulator,
        case,
        "CreateIntegration",
        &format!("/v2/apis/{api_id}/integrations"),
        json!({
            "integrationType": "AWS_PROXY",
            "integrationUri": function_arn,
            "integrationMethod": "POST"
        }),
    )
    .await;
    created(
        emulator,
        case,
        "CreateRoute",
        &format!("/v2/apis/{api_id}/routes"),
        json!({
            "routeKey": "$connect",
            "target": format!("integrations/{}", text(&integration, "integrationId")),
            // `CUSTOM` is the `AuthorizationType` "for using a Lambda authorizer".
            "authorizationType": "CUSTOM",
            "authorizerId": authorizer_id
        }),
    )
    .await;
    created(
        emulator,
        case,
        "CreateStage",
        &format!("/v2/apis/{api_id}/stages"),
        json!({ "stageName": STAGE }),
    )
    .await;
    created(
        emulator,
        case,
        "CreateDeployment",
        &format!("/v2/apis/{api_id}/deployments"),
        json!({ "stageName": STAGE }),
    )
    .await;

    (api_id, authority, authorizer_id)
}

/// Read the authorizer back and assert it reports the credentials role it was given — nothing
/// here is invented for an authorizer that named none.
async fn assert_reported_credentials(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    authorizer_id: &str,
    credentials: Option<&str>,
) {
    let (status, reported) = control(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetAuthorizer answered {status} {reported}"
    );
    assert_eq!(
        reported
            .get("authorizerCredentialsArn")
            .and_then(Value::as_str),
        credentials,
        "case {case:?}: expected GetAuthorizer to report the credentials role the authorizer \
         carries, got {reported}"
    );
}

/// Point the api's standing authorizer at `credentials` — the `UpdateAuthorizer` a client makes
/// when it changes the role the gateway invokes the authorizer under, with the empty string the
/// spelling that CLEARS the member.
async fn repointed(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    authorizer_id: &str,
    credentials: &str,
) {
    let (status, updated) = control(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
        Some(json!({ "authorizerCredentialsArn": credentials })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateAuthorizer answered {status} {updated}"
    );
    assert_reported_credentials(
        emulator,
        case,
        api_id,
        authorizer_id,
        Some(credentials).filter(|value| !value.is_empty()),
    )
    .await;
}

/// Offer one opening handshake on the api's announced socket and read the answer off the wire,
/// offering it again while the gateway is still answering its own `500` and the case owes
/// another answer — what a loaded host produces transiently while a runtime is starting.
async fn offered(case: &str, authority: &str, expected: u16) -> Answered {
    let deadline = Instant::now() + DECISION_WAIT;
    loop {
        let stream = dial_loopback(case, authority).await.unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the announced socket {authority:?} must accept a connection, got \
                 {error}"
            )
        });
        let answered = answered_at(
            case,
            stream,
            authority,
            &format!("/{STAGE}?token={TOKEN}"),
            &[],
        )
        .await;
        let transient = answered.status == NO_DECISION && expected != NO_DECISION;
        if !transient || Instant::now() >= deadline {
            return answered;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Assert the handshake was ADMITTED: the `101` RFC 6455 §4.1 gives a completed opening
/// handshake, carrying the upgrade fields §4.2.2 requires of one.
fn assert_admitted(case: &str, answered: &Answered) {
    assert_eq!(
        answered.status, SWITCHING_PROTOCOLS,
        "case {case:?}: expected the authorizer's own decision to admit the connection request \
         and the handshake to complete {SWITCHING_PROTOCOLS}, got {} with head {:?}",
        answered.status, answered.head
    );
    let head = answered.head.to_ascii_lowercase();
    for field in ["upgrade: websocket", "sec-websocket-accept"] {
        assert!(
            head.contains(field),
            "case {case:?}: a completed handshake carries {field:?}, got {:?}",
            answered.head
        );
    }
}

/// Assert the handshake was REFUSED the gateway's own `500`, with none of the fields a completed
/// handshake carries: a connection request whose authorizer could not be invoked is answered
/// terminally rather than admitted.
fn assert_no_decision(case: &str, answered: &Answered) {
    assert_eq!(
        answered.status, NO_DECISION,
        "case {case:?}: expected {NO_DECISION} for an authorizer the gateway could not invoke, \
         got {} with head {:?}",
        answered.status, answered.head
    );
    assert_eq!(
        answered.message().as_deref(),
        Some(NO_DECISION_MESSAGE),
        "case {case:?}: expected the gateway's own sentence, got body {:?}",
        answered.body
    );
    let head = answered.head.to_ascii_lowercase();
    for field in ["upgrade: websocket", "sec-websocket-accept"] {
        assert!(
            !head.contains(field),
            "case {case:?}: a refused handshake carries no {field:?}, got {:?}",
            answered.head
        );
    }
}

/// RULE: the `$connect` route's `REQUEST` authorizer is invoked under a session of the role its
/// `AuthorizerCredentialsArn` names, so it happens only where API Gateway may assume that role
/// and that role may invoke the function; an authorizer that reaches no decision is the
/// gateway's own `500` on the handshake itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_connect_authorizer_is_invoked_only_under_a_role_the_gateway_may_assume() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (emulator, engine) = emulator();
        given_execution_role(&emulator, case).await;
        let function = format!("connect-gate-{index}");
        let function_arn =
            given_function(&emulator, &engine, case, &function, GATE_AND_BACKEND).await;
        // The runtime is started before the handshake, so a `500` below is a decision that could
        // not be obtained rather than a function that had not come up yet.
        started(&emulator, case, &function).await;
        let credentials = credentials_arn(
            &emulator,
            case,
            row.credentials,
            &format!("connect-authorizer-role-{index}"),
            &function_arn,
        )
        .await;
        let (_api_id, authority, _authorizer_id) =
            deployed(&emulator, case, &function_arn, credentials.as_deref()).await;

        let expected = if row.decides {
            SWITCHING_PROTOCOLS
        } else {
            NO_DECISION
        };
        let answered = offered(case, &authority, expected).await;
        if row.decides {
            assert_admitted(case, &answered);
        } else {
            assert_no_decision(case, &answered);
        }
    }
}

/// RULE, along time: the role a connection request's authorizer is invoked under is the one the
/// api's record of that authorizer names AT THAT CALL, so re-pointing a standing api's authorizer
/// at a role the gateway may assume admits the next handshake, clearing the member invokes the
/// authorizer as the gateway itself, and naming a role it may not assume refuses the next
/// handshake again.
#[tokio::test(flavor = "multi_thread")]
async fn the_connection_request_follows_the_credentials_role_the_authorizer_names_at_the_call() {
    let case = "a standing api whose authorizer is re-pointed at another credentials role";
    let (emulator, engine) = emulator();
    given_execution_role(&emulator, case).await;
    let function = "connect-gate-standing";
    let function_arn = given_function(&emulator, &engine, case, function, GATE_AND_BACKEND).await;
    started(&emulator, case, function).await;

    let untrusted = credentials_arn(
        &emulator,
        case,
        Credentials::Held {
            effect: "Allow",
            action: ASSUME_ROLE_ACTION,
            principal: "lambda.amazonaws.com",
            allows: INVOKE_FUNCTION_ACTION,
        },
        "connect-authorizer-untrusted",
        &function_arn,
    )
    .await
    .expect("a held role names an ARN");
    let trusted = credentials_arn(
        &emulator,
        case,
        ASSUMABLE,
        "connect-authorizer-trusted",
        &function_arn,
    )
    .await
    .expect("a held role names an ARN");

    let (api_id, authority, authorizer_id) =
        deployed(&emulator, case, &function_arn, Some(&untrusted)).await;

    // The steps of one standing api, each naming what the authorizer carries at that call and
    // the answer the next handshake owes.
    let steps: &[(&str, &str, u16)] = &[
        (
            "the role the gateway may not assume the api was created with",
            untrusted.as_str(),
            NO_DECISION,
        ),
        (
            "re-pointed at a role it may assume",
            trusted.as_str(),
            SWITCHING_PROTOCOLS,
        ),
        ("the member cleared altogether", "", SWITCHING_PROTOCOLS),
        (
            "re-pointed at the role it may not assume again",
            untrusted.as_str(),
            NO_DECISION,
        ),
    ];
    for (index, (step, credentials, expected)) in steps.iter().enumerate() {
        let label = format!("{case} / {step}");
        if index > 0 {
            repointed(&emulator, &label, &api_id, &authorizer_id, credentials).await;
        }
        let answered = offered(&label, &authority, *expected).await;
        if *expected == SWITCHING_PROTOCOLS {
            assert_admitted(&label, &answered);
        } else {
            assert_no_decision(&label, &answered);
        }
    }
}
