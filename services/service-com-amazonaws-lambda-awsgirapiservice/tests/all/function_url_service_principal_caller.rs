// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the caller a function URL admits when that caller is ANOTHER AWS
//! SERVICE calling as its own service principal — a CloudFront origin access control signing
//! the origin fetch of a function URL origin is the shape.
//!
//! RULE: a request that reaches a function URL is authorized against the function's
//! resource-based policy for the principal the request's CREDENTIAL speaks for, before
//! anything of the function runs — and a request another emulated service makes as its own
//! service principal, on behalf of one of its resources, speaks for THAT principal and holds no
//! identity-based policies, so the function's own policy is the only document in force on it:
//! it needs a grant naming that principal, for every action such a request is performed under
//! (`lambda:InvokeFunctionUrl` and the `lambda:InvokeFunction` behind it), whose conditions the
//! call's own `aws:SourceArn`/`aws:SourceAccount` satisfy. Until then the URL refuses the
//! request `403` with the sentence AWS words that refusal with, and the handler never runs.
//!
//! Which requests are in that class is the CALLING service's to record, under the access key id
//! of the credential it minted for the one call and signed it with
//! (`service_common::service_principal_calls`, the one directory in the shared engine both
//! sides use) — so these suites write that record themselves and reach the endpoint with that
//! credential, which is exactly what the edge's own fetch presents.
//!
//! The rows span what the rule generalises over: the policy state (none at all, one action,
//! the other action, both, a grant to another service principal, a grant to the wildcard), how
//! a grant is SCOPED (by no source condition, by the resource the call is made for, by another
//! resource, by the other `AuthType`), and whether the request's credential is one the
//! directory holds a record of at all. Every row drives a real HTTP request against a function
//! whose deployment package RUNS, so a refusal that let the handler run, or an admission that
//! answered without it, fails here.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_common::service_principal_calls::{ServicePrincipalCall, ServicePrincipalCalls};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    given_configured_url, given_function, grant, router_on, send, Answer, Endpoint,
};

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`), which is the
/// account every resource below belongs to and the one a record has to be a call of.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The service principal a CloudFront origin access control signs an origin fetch as, which is
/// the principal such a grant names.
const SIGNING_PRINCIPAL: &str = "cloudfront.amazonaws.com";

/// Another service principal, which names a different caller: a grant to it admits nothing the
/// one above asks for.
const ANOTHER_PRINCIPAL: &str = "events.amazonaws.com";

/// The action a request through a function URL reaches the ENDPOINT under.
const INVOKE_FUNCTION_URL: &str = "lambda:InvokeFunctionUrl";

/// The action the INVOCATION behind that endpoint is performed under.
const INVOKE_FUNCTION: &str = "lambda:InvokeFunction";

/// What the handler answers, so an admitted request is visibly served BY THE FUNCTION and a
/// refused one visibly is not.
const SERVED_BODY: &str = "served by the function";

/// The member either refusal carries its sentence in.
const MESSAGE_MEMBER: &str = "Message";

/// The class a refusal of this endpoint names in `x-amzn-errortype`.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// See [`ACCESS_DENIED`].
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The header every answer of a function URL names the request it answered in.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The whole sentence the URL's authorizer refuses a caller the emulator AUTHENTICATED with:
/// such a caller speaks for a principal a grant can be written for, so the refusal names the
/// two permissions a function URL request is performed under. Fixed WHOLE, with no part of it
/// taken from the request, the caller or the policy that did not admit it.
const AUTHENTICATED_FORBIDDEN_MESSAGE: &str =
    "Forbidden. Invoking a Function URL requires both the lambda:InvokeFunctionUrl and \
     lambda:InvokeFunction permissions. For troubleshooting, see: \
     https://docs.aws.amazon.com/lambda/latest/dg/urls-auth.html";

/// The handler every function below runs.
fn handler() -> String {
    format!(
        "def lambda_handler(event, context):\n    \
         return {{'statusCode': 200, 'body': '{SERVED_BODY}'}}\n"
    )
}

/// The ARN of the resource a signed call is made ON BEHALF OF: a CloudFront distribution, whose
/// ARN names no Region, as the one an origin access control signs for.
fn distribution_arn(id: &str) -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:distribution/{id}")
}

/// A SigV4 credential scope naming `access_key_id`, scoped to this service's signing name: what
/// a call signed with the credential a service minted for it carries. Nothing in it is verified
/// — these suites turn request authentication off — so what the rows vary is WHICH access key
/// id the request presents, which is what the shared directory is keyed by.
fn credential_scope(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/us-east-1/lambda/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// Record that the call signed with `access_key_id` is being made as `principal` on behalf of
/// `source_arn`, for as long as this test needs it — the same record the calling service writes
/// while its call is in flight.
fn remember_call(
    engine: &Arc<engine::InMemoryEngine>,
    access_key_id: &str,
    principal: &str,
    source_arn: &str,
) {
    let now = SystemTime::now();
    let recorded = engine
        .state::<ServicePrincipalCalls>()
        .lock()
        .remember(
            access_key_id.to_string(),
            ServicePrincipalCall {
                principal: principal.to_string(),
                source_arn: source_arn.to_string(),
                source_account: ACCOUNT.to_string(),
                // Well past one in-process request: what ENDS a real record is the calling
                // service dropping it, and nothing here waits on the clock.
                expires_at: now + Duration::from_secs(600),
            },
            now,
        );
    assert!(
        recorded,
        "setup: the directory must record the call signed with {access_key_id:?}"
    );
}

/// One statement `AddPermission` is asked for: `action` granted to `principal`, scoped by the
/// optional `source_arn` and the optional function-URL `auth_type`.
fn statement_for(
    sid: &str,
    action: &str,
    principal: &str,
    source_arn: Option<&str>,
    auth_type: Option<&str>,
) -> Value {
    let mut asked = json!({
        "StatementId": sid,
        "Action": action,
        "Principal": principal,
    });
    if let Some(source_arn) = source_arn {
        asked["SourceArn"] = json!(source_arn);
    }
    if let Some(auth_type) = auth_type {
        asked["FunctionUrlAuthType"] = json!(auth_type);
    }
    asked
}

/// One request to `endpoint` presenting the credential `access_key_id` names.
async fn request(router: &MultiServiceRouter, endpoint: &Endpoint, access_key_id: &str) -> Answer {
    let authorization = credential_scope(access_key_id);
    send(
        router,
        "GET",
        &endpoint.host,
        "/probe",
        &[],
        &[
            ("authorization", authorization.as_str()),
            ("x-amz-date", "20260101T000000Z"),
        ],
    )
    .await
}

/// The document the authorizer owes a refusal of a caller it AUTHENTICATED, asserted whole: the
/// status, the class, the one member and its whole sentence, an id for the request it refused,
/// and nothing of the run.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 403,
        "case {case:?}: expected HTTP 403, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.header(ERROR_TYPE_HEADER).as_deref(),
        Some(ACCESS_DENIED),
        "case {case:?}: expected the class {ACCESS_DENIED} in {ERROR_TYPE_HEADER}, got {:?}",
        answer.header(ERROR_TYPE_HEADER)
    );
    assert_eq!(
        answer.json(),
        json!({ MESSAGE_MEMBER: AUTHENTICATED_FORBIDDEN_MESSAGE }),
        "case {case:?}: expected the authorizer's whole refusal document, got {}",
        answer.text()
    );
    assert!(
        answer
            .header(REQUEST_ID_HEADER)
            .is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the refusal to name the request it refused, got {:?}",
        answer.header(REQUEST_ID_HEADER)
    );
    assert!(
        !answer.text().contains(SERVED_BODY),
        "case {case:?}: expected nothing of the function's own answer, got {}",
        answer.summary()
    );
}

/// One row of the admission table.
struct Row {
    case: &'static str,
    /// The function the row stands up, so each row is decided on its own policy.
    function: &'static str,
    /// The statements the function's policy carries, none at all for an empty list.
    statements: Vec<Value>,
    /// Whether the request's credential is one the shared directory holds a record of — `false`
    /// for a request decided as the credential's own principal instead.
    recorded: bool,
    /// The status the endpoint answers.
    status: u16,
}

/// RULE: a function URL admits a call made as a service principal exactly while the function's
/// own resource-based policy grants THAT principal every action the request is performed under,
/// for the resource the call is made on behalf of — and refuses every other such call with the
/// authorizer's own `403` and nothing of the function run.
#[tokio::test]
async fn a_function_url_admits_a_service_principal_its_policy_grants() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let signing_key = "EMULATORSPCALLONE";
    let distribution = distribution_arn("E1SIGNINGEXMPL");
    let other_distribution = distribution_arn("E2OTHEREXAMPL");
    remember_call(&engine, signing_key, SIGNING_PRINCIPAL, &distribution);

    let rows: Vec<Row> = vec![
        Row {
            case: "no policy at all",
            function: "sp-no-policy",
            statements: Vec::new(),
            recorded: true,
            status: 403,
        },
        Row {
            case: "both actions granted to the signing principal, scoped to the calling resource",
            function: "sp-both-scoped",
            statements: vec![
                statement_for(
                    "url",
                    INVOKE_FUNCTION_URL,
                    SIGNING_PRINCIPAL,
                    Some(&distribution),
                    None,
                ),
                statement_for(
                    "invoke",
                    INVOKE_FUNCTION,
                    SIGNING_PRINCIPAL,
                    Some(&distribution),
                    None,
                ),
            ],
            recorded: true,
            status: 200,
        },
        Row {
            case: "both actions granted to the signing principal with no source condition",
            function: "sp-both-unscoped",
            statements: vec![
                statement_for("url", INVOKE_FUNCTION_URL, SIGNING_PRINCIPAL, None, None),
                statement_for("invoke", INVOKE_FUNCTION, SIGNING_PRINCIPAL, None, None),
            ],
            recorded: true,
            status: 200,
        },
        Row {
            case: "only the endpoint's own action granted to the signing principal",
            function: "sp-endpoint-only",
            statements: vec![statement_for(
                "url",
                INVOKE_FUNCTION_URL,
                SIGNING_PRINCIPAL,
                Some(&distribution),
                None,
            )],
            recorded: true,
            status: 403,
        },
        Row {
            case: "only the invocation behind it granted to the signing principal",
            function: "sp-invoke-only",
            statements: vec![statement_for(
                "invoke",
                INVOKE_FUNCTION,
                SIGNING_PRINCIPAL,
                Some(&distribution),
                None,
            )],
            recorded: true,
            status: 403,
        },
        Row {
            case: "both actions granted, scoped to another resource of the calling service",
            function: "sp-other-source",
            statements: vec![
                statement_for(
                    "url",
                    INVOKE_FUNCTION_URL,
                    SIGNING_PRINCIPAL,
                    Some(&other_distribution),
                    None,
                ),
                statement_for(
                    "invoke",
                    INVOKE_FUNCTION,
                    SIGNING_PRINCIPAL,
                    Some(&other_distribution),
                    None,
                ),
            ],
            recorded: true,
            status: 403,
        },
        Row {
            case: "both actions granted to another service principal",
            function: "sp-other-principal",
            statements: vec![
                statement_for("url", INVOKE_FUNCTION_URL, ANOTHER_PRINCIPAL, None, None),
                statement_for("invoke", INVOKE_FUNCTION, ANOTHER_PRINCIPAL, None, None),
            ],
            recorded: true,
            status: 403,
        },
        Row {
            case: "both actions granted to everyone, which names this principal too",
            function: "sp-wildcard",
            statements: vec![
                statement_for("url", INVOKE_FUNCTION_URL, "*", None, None),
                statement_for("invoke", INVOKE_FUNCTION, "*", None, None),
            ],
            recorded: true,
            status: 200,
        },
        Row {
            case: "both actions granted to the signing principal for the other auth type",
            function: "sp-other-auth-type",
            statements: vec![
                statement_for(
                    "url",
                    INVOKE_FUNCTION_URL,
                    SIGNING_PRINCIPAL,
                    None,
                    Some("NONE"),
                ),
                statement_for("invoke", INVOKE_FUNCTION, SIGNING_PRINCIPAL, None, Some("NONE")),
            ],
            recorded: true,
            status: 403,
        },
        Row {
            // The contrast that says what the RECORD decides: the same request, carrying a
            // credential the directory holds no record of, is decided as the principal that
            // credential speaks for — this emulator's own account credential, which no IAM
            // policy bounds — and is served with no grant at all.
            case: "no policy at all, presenting a credential nothing recorded",
            function: "sp-unrecorded",
            statements: Vec::new(),
            recorded: false,
            status: 200,
        },
    ];

    for row in &rows {
        given_function(&router, row.function, &handler()).await;
        let endpoint =
            given_configured_url(&router, row.function, None, "AWS_IAM", &Value::Null).await;
        for statement in &row.statements {
            grant(&router, row.function, None, statement).await;
        }
        let key = if row.recorded {
            signing_key
        } else {
            "EMULATORNORECORD"
        };
        let answer = request(&router, &endpoint, key).await;
        if row.status == 200 {
            assert_eq!(
                (answer.status, answer.text()),
                (200, SERVED_BODY.to_string()),
                "case {:?}: expected the function's own answer, got {}",
                row.case,
                answer.summary()
            );
        } else {
            assert_refused(row.case, &answer);
        }
    }
}

/// RULE: a request the emulator AUTHENTICATED nothing of speaks for nobody, whatever credential
/// it names: presenting the access key id of a cross-service call in flight — in the query,
/// where a presigned request carries one, with no `Authorization` header at all — makes an
/// anonymous request no service's call, so a policy that grants only that service principal
/// admits it nowhere.
#[tokio::test]
async fn an_unauthenticated_request_is_not_admitted_as_the_service_principal_it_names() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let signing_key = "EMULATORSPCALLTHREE";
    let distribution = distribution_arn("E4CLAIMEXAMPL");
    remember_call(&engine, signing_key, SIGNING_PRINCIPAL, &distribution);

    let function = "sp-unauthenticated-claim";
    given_function(&router, function, &handler()).await;
    // A `NONE` URL, which is the endpoint an unauthenticated request reaches at all, with both
    // actions granted to the signing principal and to nobody else.
    let endpoint = given_configured_url(&router, function, None, "NONE", &Value::Null).await;
    for (sid, action) in [("url", INVOKE_FUNCTION_URL), ("invoke", INVOKE_FUNCTION)] {
        grant(
            &router,
            function,
            None,
            &statement_for(sid, action, SIGNING_PRINCIPAL, Some(&distribution), None),
        )
        .await;
    }

    // The request names that credential where a presigned one carries it, and presents no
    // `Authorization` header, so nothing authenticated it.
    let claimed = send(
        &router,
        "GET",
        &endpoint.host,
        &format!(
            "/probe?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential={signing_key}%2F20260101%2F\
             us-east-1%2Flambda%2Faws4_request&X-Amz-Date=20260101T000000Z&X-Amz-SignedHeaders=\
             host&X-Amz-Signature=not-verified"
        ),
        &[],
        &[],
    )
    .await;
    let case = "an unsigned request naming an in-flight call's credential";
    assert_eq!(
        claimed.status, 403,
        "case {case:?}: expected the endpoint to refuse a request nothing authenticated, got {}",
        claimed.summary()
    );
    assert!(
        !claimed.text().contains(SERVED_BODY),
        "case {case:?}: expected nothing of the function's own answer, got {}",
        claimed.summary()
    );
    assert_ne!(
        claimed.json(),
        json!({ MESSAGE_MEMBER: AUTHENTICATED_FORBIDDEN_MESSAGE }),
        "case {case:?}: expected the sentence for a caller nothing authenticated, got {}",
        claimed.text()
    );
}

/// RULE: the grant has an observable effect on the very next request, and the authorizer's
/// refusal is worded for the CALLER it refused — a caller the emulator authenticated is told
/// which permissions a function URL request is performed under, and a caller nothing
/// authenticated reads the authorizer's own sentence, which says nothing of them.
#[tokio::test]
async fn the_grant_opens_the_url_and_the_refusal_is_worded_for_the_caller() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let signing_key = "EMULATORSPCALLTWO";
    let distribution = distribution_arn("E3GRANTEXAMPL");
    remember_call(&engine, signing_key, SIGNING_PRINCIPAL, &distribution);

    let function = "sp-grant-effect";
    given_function(&router, function, &handler()).await;
    let endpoint = given_configured_url(&router, function, None, "AWS_IAM", &Value::Null).await;

    // Before any grant: the function carries no resource-based policy at all, so the signed
    // call is refused and nothing of the function runs for it.
    let refused = request(&router, &endpoint, signing_key).await;
    assert_refused("before any grant", &refused);

    // The two grants the calling service's own documentation asks for, scoped to the resource
    // the call is made on behalf of.
    for (sid, action) in [("url", INVOKE_FUNCTION_URL), ("invoke", INVOKE_FUNCTION)] {
        grant(
            &router,
            function,
            None,
            &statement_for(sid, action, SIGNING_PRINCIPAL, Some(&distribution), None),
        )
        .await;
    }

    // The identical request is then served BY THE FUNCTION: the grant decides the next request
    // and nothing had to be re-created for it.
    let served = request(&router, &endpoint, signing_key).await;
    assert_eq!(
        (served.status, served.text()),
        (200, SERVED_BODY.to_string()),
        "case \"after both grants\": expected the function's own answer, got {}",
        served.summary()
    );

    // And a caller nothing authenticated, on a `NONE` URL whose policy admits nobody, reads the
    // authorizer's own sentence instead — the same status and class, a different body.
    let public = "sp-anonymous-wording";
    given_function(&router, public, &handler()).await;
    let open = given_configured_url(&router, public, None, "NONE", &Value::Null).await;
    let anonymous = send(&router, "GET", &open.host, "/probe", &[], &[]).await;
    let case = "a caller nothing authenticated";
    assert_eq!(
        (
            anonymous.status,
            anonymous.header(ERROR_TYPE_HEADER).as_deref().map(str::to_string)
        ),
        (403, Some(ACCESS_DENIED.to_string())),
        "case {case:?}: expected the same status and class, got {}",
        anonymous.summary()
    );
    assert_ne!(
        anonymous.json(),
        json!({ MESSAGE_MEMBER: AUTHENTICATED_FORBIDDEN_MESSAGE }),
        "case {case:?}: expected a sentence that names no permission a grant could be written \
         for, got {}",
        anonymous.text()
    );
    assert!(
        !anonymous.text().contains(SERVED_BODY),
        "case {case:?}: expected nothing of the function's own answer, got {}",
        anonymous.summary()
    );
}
