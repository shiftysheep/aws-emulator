// SPDX-License-Identifier: CC0-1.0

//! How each SURFACE of this service words a request it refuses at the boundary.
//!
//! THE RULE under test, in three halves:
//!
//! * the service's general envelope states the MEMBER PATH and the REQUIREMENT only — an
//!   enumerated type's value set listed in the order the front door in front of it
//!   enumerates that set (ascending bucket of each value's own string hash, the order of a
//!   hash table keyed on the values themselves), and a `@length` bound stated with no value
//!   at all whatever shape broke it: a list and a map have no scalar rendering to quote, and
//!   a string's own characters are withheld too;
//! * the IDENTITY surface words a `@required` member the request did not carry as its own
//!   sentence instead: the member and the requirement in prose, with no clause count around
//!   it;
//! * the PAYMENTS surface words its own refusals instead: one sentence naming the parameter
//!   as the request carries it — a header-bound member by its HEADER — and the requirement
//!   in prose, with no clause count around it.
//!
//! Each half is a property of the SURFACE rather than of one operation or one member, so the
//! rows span the operations, the members, the bindings the value arrived in and the
//! constraint classes each half covers — including enumerated types and operations no report
//! cited.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the routes, the status codes and the `restJson1` error bodies are exercised and
//! not just the handler functions.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::label;

/// The error code every refusal under test carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A payment-manager ARN inside `PaymentManagerArn`'s own pattern and length (len 66..2048,
/// `^arn:(aws|aws-[a-z0-9-]+):bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:payment-manager/\
/// [a-z0-9]([a-z0-9-]{0,47}[a-z0-9])?-[a-z0-9]{10}$`), so a row about another member of the
/// same request is refused for that member alone.
const MANAGER_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:000000000000:payment-manager/demo-manager-0123456789";

/// The two headers the payments surface carries its caller identity in (source: smithy_query
/// query="operation" operation="ListPaymentSessions").
const USER_ID_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Payments-User-Id";
const AGENT_NAME_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Payments-Agent-Name";

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request and return its status and parsed JSON body. The SigV4 credential scope
/// is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, value.as_str());
    }
    let response = router
        .dispatch(request.body(payload).expect("build the request"))
        .await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One row: the request to send and the whole message it must be refused with.
struct Case {
    name: &'static str,
    method: &'static str,
    path: String,
    headers: Vec<(&'static str, String)>,
    body: Option<Value>,
    expected: String,
    /// A fragment the message must NOT carry — the value the request submitted, which
    /// neither half of the rule echoes.
    withheld: Option<String>,
}

/// Run `cases`, asserting each is the 400 `ValidationException` carrying exactly its
/// message.
async fn refuse_each(router: &MultiServiceRouter, cases: Vec<Case>) {
    for row in cases {
        let Case {
            name: case,
            method,
            path,
            headers,
            body,
            expected,
            withheld,
        } = row;
        let (status, refused) = send(router, method, &path, &headers, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: expected message {expected:?}, got {:?}",
            message(&refused)
        );
        if let Some(withheld) = withheld {
            assert!(
                !message(&refused).contains(&withheld),
                "case {case:?}: the message must not echo {withheld:?}, got {:?}",
                message(&refused)
            );
        }
    }
}

/// The whole message a value outside an enumerated type's value set is refused with.
fn enum_refusal(member: &str, values: &[&str]) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy enum value set: [{}]",
        values.join(", ")
    )
}

/// A value outside an enumerated type's set is refused with the type's values in the order
/// the front door enumerates them, whichever operation and whichever binding carried it.
///
/// The orders below are the ones that order yields for these types' declared value sets
/// (`service_common::validation_message::hashed_enum_order` over
/// `agentcore::ops::types::RECOMMENDATION_STATUS_VALUES`, `BROWSER_SESSION_STATUS_VALUES`
/// and `CODE_INTERPRETER_SESSION_STATUS_VALUES`), written out so the row states the
/// expectation rather than restating the code.
#[tokio::test]
async fn an_enum_value_set_is_listed_in_the_order_the_front_door_enumerates_it() {
    let router = emulator();
    let cases = vec![
        Case {
            name: "ListRecommendations, the filter bound to a query parameter",
            method: "GET",
            path: "/recommendations?status=NOT_A_STATUS".to_string(),
            headers: Vec::new(),
            body: None,
            expected: enum_refusal(
                "statusFilter",
                &["IN_PROGRESS", "DELETING", "COMPLETED", "PENDING", "FAILED"],
            ),
            withheld: Some("NOT_A_STATUS".to_string()),
        },
        Case {
            name: "ListBrowserSessions, the filter in the body",
            method: "POST",
            path: format!("/browsers/{}/sessions/list", label("browser-1")),
            headers: Vec::new(),
            body: Some(json!({"status": "STOPPED"})),
            expected: enum_refusal("status", &["TERMINATED", "READY"]),
            withheld: Some("STOPPED".to_string()),
        },
        Case {
            // An operation and an enumerated type no report cited: the order belongs to the
            // TYPE, so it needs nothing added for this one.
            name: "ListCodeInterpreterSessions, another operation of the same shape",
            method: "POST",
            path: format!(
                "/code-interpreters/{}/sessions/list",
                label("aws.codeinterpreter.v1")
            ),
            headers: Vec::new(),
            body: Some(json!({"status": "STOPPED"})),
            expected: enum_refusal("status", &["TERMINATED", "READY"]),
            withheld: Some("STOPPED".to_string()),
        },
    ];
    refuse_each(&router, cases).await;
}

/// A `@length` bound broken by a COLLECTION states the member and the requirement and no
/// value: the walk's own `<n> items` summary is not something any caller sent.
#[tokio::test]
async fn a_collection_past_or_below_its_length_states_no_value() {
    let router = emulator();
    let cases = vec![
        Case {
            name: "SearchRegistryRecords with two registry ids, one past its maximum",
            method: "POST",
            path: "/registry-records/search".to_string(),
            headers: Vec::new(),
            body: Some(json!({
                "searchQuery": "payments",
                // `RegistryId` admits 12..16 alphanumerics, or a registry ARN.
                "registryIds": ["registryOne123", "registryTwo123"],
            })),
            expected: "1 validation error detected: Value at 'registryIds' failed to satisfy \
                       constraint: Member must have length less than or equal to 1"
                .to_string(),
            withheld: Some("items".to_string()),
        },
        Case {
            name: "SearchRegistryRecords with no registry id at all, one below its minimum",
            method: "POST",
            path: "/registry-records/search".to_string(),
            headers: Vec::new(),
            body: Some(json!({"searchQuery": "payments", "registryIds": []})),
            expected: "1 validation error detected: Value at 'registryIds' failed to satisfy \
                       constraint: Member must have length greater than or equal to 1"
                .to_string(),
            withheld: Some("items".to_string()),
        },
    ];
    refuse_each(&router, cases).await;
}

/// A type this ENDPOINT publishes a value set of its own for is enumerated as the endpoint
/// publishes it — a value the shipped model snapshot has not caught up with included — rather
/// than as the snapshot declares it.
///
/// A caller corrects its request from the enumeration, so the enumeration has to be the
/// endpoint's: `RecommendationType` is published with a third member beside the two the
/// snapshot declares. Which values the member ADMITS is still the model's, so the request below
/// is refused either way; what this pins is the set the refusal NAMES.
#[tokio::test]
async fn a_published_enum_value_set_is_listed_as_the_endpoint_publishes_it() {
    let router = emulator();
    let cases = vec![Case {
        name: "StartRecommendation, a type outside the published set",
        method: "POST",
        path: "/recommendations".to_string(),
        headers: Vec::new(),
        body: Some(json!({
            "name": "checkout_flow",
            "type": "NOT_A_RECOMMENDATION_TYPE",
            "recommendationConfig": {"systemPromptRecommendationConfig": {
                "systemPrompt": {"text": "You are a careful checkout assistant."},
                "agentTraces": {"sessionSpans": [{
                    "name": "agent.turn.0",
                    "traceId": "00000000000000000000000000000000",
                    "attributes": {"gen_ai.system": "bedrock-agentcore"},
                }]},
            }},
        })),
        expected: enum_refusal(
            "type",
            &[
                "TOOL_DESCRIPTION_RECOMMENDATION",
                "SYSTEM_PROMPT_RECOMMENDATION",
                "HARNESS_RECOMMENDATION",
            ],
        ),
        withheld: Some("NOT_A_RECOMMENDATION_TYPE".to_string()),
    }];
    refuse_each(&router, cases).await;
}

/// The whole message a STRING below its `@length` minimum is refused with.
fn below_the_length(member: &str, min: usize) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have length greater than or equal to {min}"
    )
}

/// The whole message a STRING past its `@length` maximum is refused with.
fn above_the_length(member: &str, max: usize) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {max}"
    )
}

/// The clause half this rule drops: whatever the request submitted, the message never opens
/// a clause with the value the framework would quote there.
fn quoted_value() -> Option<String> {
    Some("Value '".to_string())
}

/// A `@length` bound broken by a STRING states the member and the requirement and no value
/// either — the same half of the rule a collection's bound is stated with.
///
/// The rows span what the rule generalises over: the operation and the surface it belongs to,
/// the member and the shape that declares its bound, which SIDE of the bound the value fell
/// outside, how far outside it fell, and the binding the value arrived in (a body member and
/// a URI label).
#[tokio::test]
async fn a_string_past_or_below_its_length_states_no_value() {
    let router = emulator();
    // A `userToken` inside `UserTokenType`'s own pattern, so a row about the other member of
    // that request is refused for that member alone.
    let user_token = "aaa.bbb.ccc";
    let cases = vec![
        Case {
            // `WorkloadIdentityNameType` admits 3..255 characters (source: smithy_query
            // query="operation" operation="GetWorkloadAccessToken").
            name: "GetWorkloadAccessToken with a workload name one character short",
            method: "POST",
            path: "/identities/GetWorkloadAccessToken".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "ab"})),
            expected: below_the_length("workloadName", 3),
            withheld: quoted_value(),
        },
        Case {
            name: "GetWorkloadAccessToken with a one-character workload name",
            method: "POST",
            path: "/identities/GetWorkloadAccessToken".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "a"})),
            expected: below_the_length("workloadName", 3),
            withheld: quoted_value(),
        },
        Case {
            // The far side of the same bound.
            name: "GetWorkloadAccessToken with a workload name one character too long",
            method: "POST",
            path: "/identities/GetWorkloadAccessToken".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "w".repeat(256)})),
            expected: above_the_length("workloadName", 255),
            withheld: quoted_value(),
        },
        Case {
            // Another operation declaring the same shape: the rule is the service's.
            name: "GetWorkloadAccessTokenForJWT with a workload name below the minimum",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForJWT".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "ab", "userToken": user_token})),
            expected: below_the_length("workloadName", 3),
            withheld: quoted_value(),
        },
        Case {
            // `UserIdType` admits 1..128 characters.
            name: "GetWorkloadAccessTokenForUserId with a user id past its maximum",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForUserId".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "demo.agent", "userId": "u".repeat(129)})),
            expected: above_the_length("userId", 128),
            withheld: quoted_value(),
        },
        Case {
            name: "GetWorkloadAccessTokenForUserId with an empty user id",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForUserId".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "demo.agent", "userId": ""})),
            expected: below_the_length("userId", 1),
            withheld: quoted_value(),
        },
        Case {
            // `CredentialProviderName` admits 1..128 characters.
            name: "GetResourceApiKey with a provider name past its maximum",
            method: "POST",
            path: "/identities/api-key".to_string(),
            headers: Vec::new(),
            body: Some(json!({
                "workloadIdentityToken": "a-presented-token",
                "resourceCredentialProviderName": "p".repeat(129),
            })),
            expected: above_the_length("resourceCredentialProviderName", 128),
            withheld: quoted_value(),
        },
        Case {
            name: "GetResourcePaymentToken with a provider name far past its maximum",
            method: "POST",
            path: "/identities/payment/token".to_string(),
            headers: Vec::new(),
            body: Some(json!({
                "workloadIdentityToken": "a-presented-token",
                "resourceCredentialProviderName": "p".repeat(400),
                "paymentTokenRequest": {
                    "coinbaseCdpTokenRequest": {
                        "requestMethod": "GET",
                        "requestPath": "/v2/accounts",
                    },
                },
            })),
            expected: above_the_length("resourceCredentialProviderName", 128),
            withheld: quoted_value(),
        },
        Case {
            // Another surface of this service, and the value in a URI LABEL rather than in
            // the body: `MemoryRecordId` admits 40..50 characters and the expression
            // `^mem-[a-zA-Z0-9-_]*$`, so a short id inside that expression breaks the bound
            // alone.
            name: "DeleteMemoryRecord with a record id below its minimum",
            method: "DELETE",
            path: "/memories/demo-memory-0123456789/memoryRecords/mem-short".to_string(),
            headers: Vec::new(),
            body: None,
            expected: below_the_length("memoryRecordId", 40),
            withheld: quoted_value(),
        },
    ];
    refuse_each(&router, cases).await;
}

/// The IDENTITY surface states its own sentence for a `@required` member the request did not
/// carry: the member as the model spells it and the requirement in prose, with no clause
/// count and no constraint sentence around it.
///
/// The rows span the operations of that surface, the members (a name, a token, a user id, a
/// union and an enumerated member) and — as the contrast that bounds the rule — a required
/// member of ANOTHER surface, which keeps the service's general envelope.
#[tokio::test]
async fn an_absent_required_member_of_the_identity_surface_names_the_member() {
    let router = emulator();
    // The envelope the identity sentence replaces: no row of that surface may carry it.
    let no_envelope = Some("validation error".to_string());
    let cases = vec![
        Case {
            name: "GetWorkloadAccessToken carrying no workload name at all",
            method: "POST",
            path: "/identities/GetWorkloadAccessToken".to_string(),
            headers: Vec::new(),
            body: Some(json!({})),
            expected: "workloadName must not be null".to_string(),
            withheld: no_envelope.clone(),
        },
        Case {
            name: "GetWorkloadAccessTokenForJWT carrying only the user token",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForJWT".to_string(),
            headers: Vec::new(),
            body: Some(json!({"userToken": "aaa.bbb.ccc"})),
            expected: "workloadName must not be null".to_string(),
            withheld: no_envelope.clone(),
        },
        Case {
            // The other member of the same request: the sentence names whichever member is
            // absent.
            name: "GetWorkloadAccessTokenForJWT carrying only the workload name",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForJWT".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "demo.agent"})),
            expected: "userToken must not be null".to_string(),
            withheld: no_envelope.clone(),
        },
        Case {
            name: "GetWorkloadAccessTokenForUserId carrying no user id",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForUserId".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "demo.agent"})),
            expected: "userId must not be null".to_string(),
            withheld: no_envelope.clone(),
        },
        Case {
            name: "GetResourceApiKey presenting no workload identity token",
            method: "POST",
            path: "/identities/api-key".to_string(),
            headers: Vec::new(),
            body: Some(json!({"resourceCredentialProviderName": "demo-provider"})),
            expected: "workloadIdentityToken must not be null".to_string(),
            withheld: no_envelope.clone(),
        },
        Case {
            // A member modelled as a UNION rather than a string.
            name: "GetResourcePaymentToken carrying no payment token request",
            method: "POST",
            path: "/identities/payment/token".to_string(),
            headers: Vec::new(),
            body: Some(json!({
                "workloadIdentityToken": "a-presented-token",
                "resourceCredentialProviderName": "demo-provider",
            })),
            expected: "paymentTokenRequest must not be null".to_string(),
            withheld: no_envelope.clone(),
        },
        Case {
            // Another operation of the same surface, and an enumerated member.
            name: "GetResourceOauth2Token naming no OAuth2 flow",
            method: "POST",
            path: "/identities/oauth2/token".to_string(),
            headers: Vec::new(),
            body: Some(json!({
                "workloadIdentityToken": "a-presented-token",
                "resourceCredentialProviderName": "demo-provider",
                "scopes": ["read"],
            })),
            expected: "oauth2Flow must not be null".to_string(),
            withheld: no_envelope,
        },
        Case {
            // The contrast: another surface's absent required member keeps the envelope, so
            // the sentence above is the identity surface's and not the service's.
            name: "GetBrowserSession naming no session, another surface",
            method: "GET",
            path: format!("/browsers/{}/sessions/get", label("aws.browser.v1")),
            headers: Vec::new(),
            body: None,
            expected: "1 validation error detected: Value at 'sessionId' failed to satisfy \
                       constraint: Member must not be null"
                .to_string(),
            withheld: None,
        },
    ];
    refuse_each(&router, cases).await;
}

/// A parameter of that surface the request carried EMPTY is reported as a parameter that was
/// not PROVIDED — by the name the API spells it with — rather than as a value below the
/// `@length` minimum its shape declares.
///
/// The contrast that bounds it: a member the same surface refuses against a length minimum of
/// its own keeps the service's general envelope, so the sentence belongs to the parameter and
/// not to every empty value.
#[tokio::test]
async fn an_empty_identity_parameter_is_reported_as_one_that_was_not_provided() {
    let router = emulator();
    let cases = vec![
        Case {
            name: "GetWorkloadAccessTokenForJWT carrying an empty user token",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForJWT".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "demo.agent", "userToken": ""})),
            expected: "Missing required UserToken parameter".to_string(),
            withheld: Some("validation error".to_string()),
        },
        Case {
            // The same request's other member, left empty: `workloadName` is not one of
            // those parameters, so its own constraints are stated in the envelope.
            name: "GetWorkloadAccessTokenForJWT carrying an empty workload name",
            method: "POST",
            path: "/identities/GetWorkloadAccessTokenForJWT".to_string(),
            headers: Vec::new(),
            body: Some(json!({"workloadName": "", "userToken": "aaa.bbb.ccc"})),
            expected: "2 validation errors detected: Value at 'workloadName' failed to \
                       satisfy constraint: Member must have length greater than or equal to \
                       3; Value at 'workloadName' failed to satisfy constraint: Member must \
                       satisfy regular expression pattern: [A-Za-z0-9_.-]+"
                .to_string(),
            withheld: Some("Missing required".to_string()),
        },
    ];
    refuse_each(&router, cases).await;
}

/// The PAYMENTS surface states its own sentence: the parameter as the request carries it and
/// the requirement in prose, for every operation of that surface and for the member that
/// addresses the payment manager as well as the two the caller's identity arrives in.
#[tokio::test]
async fn the_payments_surface_states_its_own_refusal_sentence() {
    let router = emulator();
    let manager_sentence =
        "paymentManagerArn is missing or does not match the required pattern".to_string();
    let cases = vec![
        Case {
            name: "ListPaymentSessions carrying no payment manager at all",
            method: "POST",
            path: "/payments/listPaymentSessions".to_string(),
            headers: Vec::new(),
            body: Some(json!({})),
            expected: manager_sentence.clone(),
            withheld: Some("validation error".to_string()),
        },
        Case {
            name: "ListPaymentSessions naming a manager that is no ARN",
            method: "POST",
            path: "/payments/listPaymentSessions".to_string(),
            headers: Vec::new(),
            body: Some(json!({"paymentManagerArn": "not-an-arn"})),
            expected: manager_sentence.clone(),
            withheld: Some("not-an-arn".to_string()),
        },
        Case {
            name: "ListPaymentSessions naming a manager ARN of another service",
            method: "POST",
            path: "/payments/listPaymentSessions".to_string(),
            headers: Vec::new(),
            body: Some(json!({
                "paymentManagerArn":
                    "arn:aws:bedrock:us-east-1:000000000000:payment-manager/demo-manager-0123456789",
            })),
            expected: manager_sentence.clone(),
            // The modelled expression is not quoted back.
            withheld: Some("payment-manager/[a-z0-9]".to_string()),
        },
        Case {
            // Another operation of the same surface: the sentence belongs to the surface.
            name: "ListPaymentInstruments carrying no payment manager",
            method: "POST",
            path: "/payments/listPaymentInstruments".to_string(),
            headers: Vec::new(),
            body: Some(json!({})),
            expected: manager_sentence.clone(),
            withheld: Some("validation error".to_string()),
        },
        Case {
            name: "ListPaymentSessions with a user id past the length its header admits",
            method: "POST",
            path: "/payments/listPaymentSessions".to_string(),
            headers: vec![(USER_ID_HEADER, "u".repeat(121))],
            body: Some(json!({"paymentManagerArn": MANAGER_ARN})),
            expected: format!("{USER_ID_HEADER} must not exceed 120 characters."),
            withheld: Some("u".repeat(121)),
        },
        Case {
            // The same surface, the other header, another bound: one rule, not one row. The
            // AGENT NAME is the model's observability metadata, judged once the call has got
            // past the payment manager it addresses, so its row names a manager the control
            // plane minted and lives in the suite that mounts that plane
            // (`tests/all/access_precedes_member_constraints.rs`); the USER the call is made
            // for is judged ahead of that resolution, which is the row above.
            name: "ListPaymentSessions with an agent name whose value its header admits",
            method: "POST",
            path: "/payments/listPaymentSessions".to_string(),
            headers: vec![(AGENT_NAME_HEADER, "a".repeat(256))],
            body: Some(json!({"paymentManagerArn": "not-an-arn"})),
            expected: manager_sentence.clone(),
            withheld: Some("a".repeat(256)),
        },
        Case {
            name: "GetPaymentSession, a read of the same surface, carrying no manager",
            method: "POST",
            path: "/payments/getPaymentSession".to_string(),
            headers: Vec::new(),
            body: Some(json!({"paymentSessionId": "payment-session-0123456789abcde"})),
            expected: manager_sentence,
            withheld: Some("validation error".to_string()),
        },
    ];
    refuse_each(&router, cases).await;
}

/// A member of ANOTHER surface whose name the payments surface also uses keeps the service's
/// general envelope: the payments sentence belongs to that surface's own parameters, and
/// `userId` on the identity plane is refused against its own bound, in that envelope.
#[tokio::test]
async fn another_surfaces_member_of_the_same_name_keeps_the_general_envelope() {
    let router = emulator();
    let (status, refused) = send(
        &router,
        "POST",
        "/identities/GetWorkloadAccessTokenForUserId",
        &[],
        Some(json!({"workloadName": "demo.agent", "userId": "u".repeat(129)})),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected HTTP 400 for a user id past its own length, got {status} with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        VALIDATION_EXCEPTION,
        "expected {VALIDATION_EXCEPTION}, got {refused:?}"
    );
    let stated = message(&refused);
    let expected = above_the_length("userId", 128);
    assert_eq!(
        stated, expected,
        "expected the service's general envelope for another surface's member, \
         got {stated:?} instead of {expected:?}"
    );
}
