// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service decides a request in: who may reach the resource a call addresses,
//! and only then what the call says.
//!
//! THE RULE under test: the resource a request addresses is resolved — and the caller's access
//! to it decided — BEFORE the request's own members are judged against the constraints the
//! model declares on them. So a payments call naming a payment manager the account does not
//! hold is refused `AccessDeniedException` (403) in that plane's one sentence however many of
//! its other members are at fault, and a runtime call addressed at an agent of ANOTHER account
//! is refused 403 in IAM's own sentence rather than told its `accountId` is malformed. Two
//! things precede that decision, because they say what the call is addressed TO rather than
//! what it says: the member that NAMES the manager, and the member naming the user the call is
//! made for — while the member the model carries for observability alone is judged after it.
//!
//! The rows span what the rule generalises over: the operation and surface the call belongs to
//! (instrument create, balance read, session create, instrument listing, runtime command), the
//! member that is at fault beside the resource (a `@pattern`, an enumerated value set, a
//! `@range` bound, a header's `@length`), and whether the resource the call addresses is one
//! this account holds.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! against the AgentCore control plane that OWNS a payment manager, so the statuses, the error
//! shapes and the `restJson1` bodies are exercised and not just the functions behind them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The region every request here is signed for, which is the Region this emulator answers as.
const REGION: &str = "us-east-1";

/// The role a payment manager runs under, in the form the control plane's `RoleArn` publishes.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/AgentCorePayments";

/// A manager of the modelled `PaymentManagerArn` form (length 66..2048, pattern
/// `^arn:(aws|aws-[a-z0-9-]+):bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:payment-manager/[a-z0-9]([a-z0-9-]{0,47}[a-z0-9])?-[a-z0-9]{10}$`,
/// source: `smithy_query(query="shape", shape="PaymentManagerArn")`) that no create ever
/// minted.
const GHOST_MANAGER_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:000000000000:payment-manager/ghost-9z8y7x6w5v";

/// The sentence this plane refuses a manager the account does not hold with: fixed text for
/// the error class, carrying nothing from the request.
const MANAGER_NOT_FOUND: &str = "Payment manager not found";

/// The sentence this surface refuses a call whose manager-naming member is absent or not the
/// ARN it has to be with.
const MANAGER_MEMBER_MISMATCH: &str =
    "paymentManagerArn is missing or does not match the required pattern";

/// The modelled shapes a refusal names, as `x-amzn-errortype` and the body discriminator carry
/// them.
const ACCESS_DENIED: &str = "AccessDeniedException";
/// See [`ACCESS_DENIED`].
const VALIDATION: &str = "ValidationException";

/// A connector id of the modelled `PaymentConnectorId` form, so a row about another member of
/// the same request is not also at fault on this one.
const CONNECTOR: &str = "connector-0123456789";

/// The only `PaymentInstrumentType` the model publishes (source: `smithy_query(query="shape",
/// shape="PaymentInstrumentType")`).
const INSTRUMENT_TYPE: &str = "EMBEDDED_CRYPTO_WALLET";

/// AgentCore Control and the AgentCore data plane over ONE shared engine, exactly as
/// `router/src/lib.rs` mounts them, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One HTTP exchange: the status, and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The error shape the body's discriminator names, bare.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The sentence the refusal carries under the member this service's modelled errors
    /// declare.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Send one request to this emulator. The SigV4 credential scope and the host are what route
/// it; `headers` carries the per-case header values a row sets.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Value,
) -> Answer {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.{REGION}.amazonaws.com{path}"
        ))
        .header("host", format!("bedrock-agentcore.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::from(body.to_string()))
                .expect("a well-formed request"),
        )
        .await;
    let status = response.status().as_u16();
    let received = response.into_body();
    Answer {
        status,
        body: if received.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&received).unwrap_or(Value::Null)
        },
    }
}

/// Mint a payment manager through the plane that OWNS one, and answer its ARN.
async fn minted_manager(router: &MultiServiceRouter) -> String {
    let answer = send(
        router,
        "POST",
        "/payments/managers",
        &[],
        json!({"name": "payments", "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN}),
    )
    .await;
    assert_eq!(
        answer.status, 202,
        "the control plane must mint the payment manager, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["paymentManagerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePaymentManager reported no ARN: {:?}", answer.body))
        .to_string()
}

/// The instrument-create body under `manager_arn`, with `connector` as its connector id and
/// `instrument_type` as its type, so a row can put either member at fault.
fn create_instrument(manager_arn: &str, connector: &str, instrument_type: &str) -> Value {
    json!({
        "paymentManagerArn": manager_arn,
        "paymentConnectorId": connector,
        "paymentInstrumentType": instrument_type,
        "paymentInstrumentDetails": {
            "embeddedCryptoWallet": {
                "network": "ETHEREUM",
                "linkedAccounts": [{"email": {"emailAddress": "wallet.owner@example.com"}}],
            }
        },
    })
}

/// The balance-read body, with `chain` and `token` as a row sets them.
fn read_balance(manager_arn: &str, chain: &str, token: &str) -> Value {
    json!({
        "paymentManagerArn": manager_arn,
        "paymentConnectorId": CONNECTOR,
        "paymentInstrumentId": "payment-instrument-0a1b2c3d4e5f6g7",
        "chain": chain,
        "token": token,
    })
}

/// The session-create body, with `client_token` and `expiry` as a row sets them.
fn create_session(manager_arn: &str, client_token: &str, expiry: i64) -> Value {
    json!({
        "paymentManagerArn": manager_arn,
        "clientToken": client_token,
        "expiryTimeInMinutes": expiry,
    })
}

/// One payments call of each surface, with ONE member at fault beside the manager it names:
/// the path, and the body built against whichever manager the case addresses.
fn payments_calls(manager_arn: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "CreatePaymentInstrument with a connector id outside its @pattern",
            "/payments/createPaymentInstrument",
            create_instrument(manager_arn, "x", INSTRUMENT_TYPE),
        ),
        (
            "CreatePaymentInstrument with a type outside its enumerated set",
            "/payments/createPaymentInstrument",
            create_instrument(manager_arn, CONNECTOR, "NOT_A_WALLET"),
        ),
        (
            "GetPaymentInstrumentBalance with a chain outside its enumerated set",
            "/payments/getPaymentInstrumentBalance",
            read_balance(manager_arn, "NOT_A_CHAIN", "USDC"),
        ),
        (
            "GetPaymentInstrumentBalance with a token outside its enumerated set",
            "/payments/getPaymentInstrumentBalance",
            read_balance(manager_arn, "ETHEREUM", "NOT_A_TOKEN"),
        ),
        (
            "CreatePaymentSession with a client token outside its @pattern",
            "/payments/createPaymentSession",
            create_session(manager_arn, "-", 60),
        ),
        (
            "CreatePaymentSession with an expiry outside its @range",
            "/payments/createPaymentSession",
            create_session(manager_arn, "a0123456789012345678901234567890b", 1),
        ),
    ]
}

/// A payments call naming a manager the account does not hold is refused the plane's denial
/// whatever else of its own is at fault; the SAME call against a manager the account holds is
/// refused for that member, so nothing here weakens a constraint.
#[tokio::test]
async fn the_manager_a_payments_call_addresses_is_resolved_before_its_other_members() {
    let router = emulator();
    let held = minted_manager(&router).await;

    for (case, path, body) in payments_calls(GHOST_MANAGER_ARN) {
        let refused = send(&router, "POST", path, &[], body).await;
        assert_eq!(
            refused.status, 403,
            "case {case:?} against a manager nothing minted: expected HTTP 403, got {} with \
             {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.code(),
            ACCESS_DENIED,
            "case {case:?} against a manager nothing minted: expected {ACCESS_DENIED}, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(),
            MANAGER_NOT_FOUND,
            "case {case:?} against a manager nothing minted: expected {MANAGER_NOT_FOUND:?}, \
             got {:?}",
            refused.message()
        );
    }

    for (case, path, body) in payments_calls(&held) {
        let refused = send(&router, "POST", path, &[], body).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} against the minted manager: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.code(),
            VALIDATION,
            "case {case:?} against the minted manager: expected {VALIDATION}, got {:?}",
            refused.body
        );
    }
}

/// The member that NAMES the manager is judged before the resolution: a value no payment
/// manager could be addressed by is this surface's own 400, not a decision about access.
#[tokio::test]
async fn the_member_that_names_the_manager_is_judged_before_the_resolution() {
    let router = emulator();
    // (case, the value the manager-naming member carries, `None` for a call that omits it)
    let rows: [(&str, Option<Value>); 5] = [
        ("a value that is no ARN at all", Some(json!("not-an-arn"))),
        (
            "an ARN of another resource type of this service",
            Some(json!(
                "arn:aws:bedrock-agentcore:us-east-1:000000000000:memory/one-0123456789"
            )),
        ),
        (
            "an ARN whose account field is no account id",
            Some(json!(
                "arn:aws:bedrock-agentcore:us-east-1:nope:payment-manager/ghost-9z8y7x6w5v"
            )),
        ),
        ("an empty value", Some(json!(""))),
        ("no such member at all", None),
    ];
    for (case, named) in rows {
        let mut body = create_session(GHOST_MANAGER_ARN, "-", 60);
        match named {
            Some(named) => body["paymentManagerArn"] = named,
            None => {
                body.as_object_mut()
                    .expect("the session create body is an object")
                    .remove("paymentManagerArn");
            }
        }
        let refused = send(
            &router,
            "POST",
            "/payments/createPaymentSession",
            &[],
            body,
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.message(),
            MANAGER_MEMBER_MISMATCH,
            "case {case:?}: expected {MANAGER_MEMBER_MISMATCH:?}, got {:?}",
            refused.message()
        );
    }
}

/// The header naming the USER a call is made for is judged before the resolution, and the
/// header the model carries for observability alone after it.
#[tokio::test]
async fn the_user_a_call_is_made_for_precedes_the_resolution_and_its_observability_metadata_follows()
{
    let router = emulator();
    let held = minted_manager(&router).await;
    // `UserId` is @length ..120 and `PaymentAgentName` @length ..256 (source:
    // `smithy_query(query="operation", operation="CreatePaymentInstrument")`).
    let user_header = "X-Amzn-Bedrock-AgentCore-Payments-User-Id";
    let agent_header = "X-Amzn-Bedrock-AgentCore-Payments-Agent-Name";
    let over_long_user = "u".repeat(121);
    let over_long_agent = "a".repeat(257);

    // (case, the headers, the manager the call addresses, the status, the sentence)
    type HeaderRow<'a> = (&'a str, Vec<(&'a str, String)>, &'a str, u16, String);
    let rows: Vec<HeaderRow> = vec![
        (
            "an over-long user id beside a manager nothing minted",
            vec![(user_header, over_long_user.clone())],
            GHOST_MANAGER_ARN,
            400,
            format!("{user_header} must not exceed 120 characters."),
        ),
        (
            "an over-long agent name beside a manager nothing minted",
            vec![(agent_header, over_long_agent.clone())],
            GHOST_MANAGER_ARN,
            403,
            MANAGER_NOT_FOUND.to_string(),
        ),
        (
            "an over-long agent name beside the minted manager",
            vec![(agent_header, over_long_agent.clone())],
            held.as_str(),
            400,
            format!("{agent_header} must not exceed 256 characters."),
        ),
        (
            "an over-long user id beside the minted manager",
            vec![(user_header, over_long_user.clone())],
            held.as_str(),
            400,
            format!("{user_header} must not exceed 120 characters."),
        ),
    ];
    for (case, headers, manager, status, sentence) in rows {
        let answered = send(
            &router,
            "POST",
            "/payments/createPaymentInstrument",
            &headers,
            create_instrument(manager, CONNECTOR, INSTRUMENT_TYPE),
        )
        .await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.message(),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            answered.message()
        );
    }
}

/// The ARN a runtime call addresses, as this service composes it: the agent's own id under the
/// account the request names, in the Region the request reached.
fn addressed_runtime(account_id: &str, agent_runtime_id: &str) -> String {
    format!("arn:aws:bedrock-agentcore:{REGION}:{account_id}:runtime/{agent_runtime_id}")
}

/// A runtime call addressed at an agent of ANOTHER account is refused before its members are
/// judged, in IAM's own sentence naming the agent that account holds; one addressed at this
/// account's own agent is not refused for that, and reaches the lookup that cannot find it.
///
/// The ACCOUNT a call names is what decides whose runtime it addressed, so the refusal does
/// not wait on the `@pattern` that member declares: a value outside `^[0-9]{12}$` names an
/// account this endpoint does not serve just as a well-formed foreign one does, and is
/// refused on that rather than reported as a malformed member — which is what the recorded
/// `bedrock-agentcore-runtime-command-account-id-pattern` step answers, naming the ARN
/// composed from the value as sent. The two rows below assert both spellings, so neither is
/// ever served; the addressing member of the PAYMENTS plane is recorded the other way round
/// and is asserted that way above.
///
/// The rows span the operations that bind the member (the command invocation and the agent
/// invocation), the spellings of the account the call names (another account in the form the
/// member declares, another account outside it, and this account's own), and so the two
/// answers that order produces.
#[tokio::test]
async fn a_runtime_call_addressed_at_another_account_is_refused_before_its_members() {
    let router = emulator();
    // `agentRuntimeId`'s own form (source: `smithy_query(query="shape",
    // shape="AgentRuntimeId")`); no runtime of this account answers to it.
    let agent = "probe_runtime-0a1b2c3d4e";
    let principal = service_common::caller_principal::ambient_user_arn();
    let own_account = engine::emulator_account_id();

    // (case, the route, the action it asks for, the body it carries, and how its not-found
    //  sentence names the agent: the command plane names the ARN the request addresses, which
    //  is what its own recording carries, while the invocation plane's wording is the subject
    //  of its own open issue and is left as it is.)
    let operations: [(&str, &str, Value, bool); 2] = [
        (
            "commands",
            "bedrock-agentcore:InvokeAgentRuntimeCommand",
            json!({"command": "echo hello"}),
            true,
        ),
        (
            "invocations",
            "bedrock-agentcore:InvokeAgentRuntime",
            json!({"prompt": "hello"}),
            false,
        ),
    ];
    for (route, action, body, names_the_arn) in operations {
        // (case, the `accountId` the call names, the status, the sentence)
        let rows: Vec<(&str, &str, u16, String)> = vec![
            (
                "another account, named in the form the member declares",
                "210987654321",
                403,
                service_common::iam_authorization::not_authorized_to_perform(
                    &principal,
                    action,
                    &addressed_runtime("210987654321", agent),
                ),
            ),
            (
                "another account whose id is shorter than the member's @pattern admits",
                "12345678",
                403,
                service_common::iam_authorization::not_authorized_to_perform(
                    &principal,
                    action,
                    &addressed_runtime("12345678", agent),
                ),
            ),
            (
                "this account's own agent, which the decision does not refuse",
                own_account,
                404,
                format!(
                    "No endpoint or agent found with qualifier 'DEFAULT' for agent '{}'",
                    if names_the_arn {
                        addressed_runtime(own_account, agent)
                    } else {
                        agent.to_string()
                    }
                ),
            ),
        ];
        for (case, account_id, status, sentence) in rows {
            let answered = send(
                &router,
                "POST",
                &format!("/runtimes/{agent}/{route}?accountId={account_id}"),
                &[],
                body.clone(),
            )
            .await;
            assert_eq!(
                answered.status, status,
                "case {case:?} on {route}: expected HTTP {status}, got {} with {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.message(),
                sentence,
                "case {case:?} on {route}: expected {sentence:?}, got {:?}",
                answered.message()
            );
        }
    }
}
