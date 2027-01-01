// SPDX-License-Identifier: CC0-1.0

//! What the runtime plane's modelled 400 `ValidationException` carries BESIDE its message,
//! for the two calls addressed to `POST /runtimes/{agentRuntimeArn}/…`.
//!
//! THE RULE: `reason` classifies which request MEMBER failed its constraints
//! (`ValidationExceptionReason` = CannotParse | FieldValidationFailed |
//! IdempotentParameterMismatchException | EventInOtherSession | ResourceConflict, source:
//! `smithy_query(query="shape", shape="ValidationExceptionReason")`) and `fieldList` names
//! those members, so a refusal decided AFTER the request walk has already found every member
//! well formed carries `message` alone — there is no member-level failure to classify or to
//! name. Members that are each well formed but do not TOGETHER address anything are such a
//! refusal: `agentRuntimeArn` targets a plain `String` and `accountId` carries its own
//! `@pattern` (source: `smithy_query(query="operation", operation="InvokeAgentRuntime")`), so
//! what the label addresses is read from the two of them after the walk is done. A refusal
//! the walk's own reading of a member is what found still carries the classification. The
//! status (400), the error code (`ValidationException`) and the message are the same either
//! way.
//!
//! The rows span what the rule generalises over: the operation (the invocation and the
//! command invocation of a runtime), the FORM of the label that addresses no runtime on its
//! own (a bare id, one with punctuation, an ARN prefix that is not an ARN, an id carrying a
//! qualifier too) and — for the classified half — the class of the member-level failure (an
//! absent `@required` member, a value outside a `@pattern`, a value under a `@length`
//! minimum).
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so what is asserted is the error body a client parses.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The modelled error code both halves of the rule answer with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `ValidationExceptionReason`'s value for a member whose value broke what its shape
/// declares — the classification the walk's own findings carry.
const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// The sentence AWS refuses a runtime call whose label is no ARN and whose request names no
/// account for the id it carries instead with. All fixed text: it quotes nothing the request
/// sent.
const AGENT_ID_WITHOUT_ACCOUNT: &str =
    "accountID is required when agentRuntimeArn is provided as agentId instead of \
     agentRuntimeArn";

/// The header `runtimeSessionId` travels in (source: `smithy_query(query="operation",
/// operation="InvokeAgentRuntime")`), whose `@length` minimum is 33.
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// Which of the two runtime calls a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuntimeCall {
    Invocation,
    Command,
}

impl RuntimeCall {
    /// The path segment after the label, which is what tells the two routes apart.
    fn segment(self) -> &'static str {
        match self {
            Self::Invocation => "invocations",
            Self::Command => "commands",
        }
    }

    /// A body the operation accepts: the invocation's payload is an opaque blob, the
    /// command's is a structure naming the command line.
    fn body(self) -> Value {
        match self {
            Self::Invocation => json!({"prompt": "hello"}),
            Self::Command => json!({"command": "echo hello"}),
        }
    }
}

/// One HTTP exchange: the status, the response headers and the body as received.
struct Exchange {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Exchange {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The wire error code: the `x-amzn-errortype` header restJson1 sets, else the body's
    /// own `__type`.
    fn error_code(&self) -> String {
        let header = self
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let code = if header.is_empty() {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            header
        };
        code.rsplit(['#', '/']).next().unwrap_or_default().to_string()
    }

    /// The members the error body carries beside the JSON envelope's own `__type`
    /// discriminator, each paired with its value.
    fn carried_members(&self) -> Vec<(String, Value)> {
        self.json()
            .as_object()
            .map(|members| {
                members
                    .iter()
                    .filter(|(name, _)| name.as_str() != "__type")
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The emulator: the runtime DATA plane under test plus the CONTROL plane that owns agent
/// runtimes, over one shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request to the data plane; the SigV4 credential scope is what routes it, and the
/// host is what separates the two planes that share this signing name.
async fn send(
    router: &MultiServiceRouter,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Exchange {
    let host = format!("bedrock-agentcore.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(request.body(bytes::Bytes::from(body.to_string())).expect("build the request"))
        .await;
    let (parts, body) = response.into_parts();
    Exchange {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A refusal no request member is at fault for carries `message` alone: every member of the
/// call is well formed, and only the two that address the runtime — taken together — fail to
/// name one, so the body carries no `reason` to classify a member by and no `fieldList` to
/// name one in.
#[tokio::test]
async fn a_label_that_addresses_no_runtime_is_refused_with_the_message_alone() {
    let router = emulator();

    // (case, which call, the label, the query string after it)
    let rows: Vec<(&str, RuntimeCall, &str, &str)> = vec![
        (
            "invocation-bare-id",
            RuntimeCall::Invocation,
            "agentRuntimeProbe",
            "",
        ),
        (
            "invocation-id-with-punctuation",
            RuntimeCall::Invocation,
            "agent_runtime-probe.2",
            "",
        ),
        (
            "invocation-an-arn-prefix-that-is-no-arn",
            RuntimeCall::Invocation,
            "arn:aws:bedrock-agentcore",
            "",
        ),
        (
            "invocation-id-with-a-qualifier",
            RuntimeCall::Invocation,
            "agentRuntimeProbe",
            "?qualifier=DEFAULT",
        ),
        (
            "command-bare-id",
            RuntimeCall::Command,
            "agentRuntimeProbe",
            "",
        ),
        (
            "command-id-with-punctuation",
            RuntimeCall::Command,
            "agent_runtime-probe.2",
            "",
        ),
        (
            "command-an-arn-prefix-that-is-no-arn",
            RuntimeCall::Command,
            "arn:aws:bedrock-agentcore",
            "",
        ),
        (
            "command-id-with-a-qualifier",
            RuntimeCall::Command,
            "agentRuntimeProbe",
            "?qualifier=DEFAULT",
        ),
    ];

    for (case, call, target, query) in rows {
        let path = format!(
            "/runtimes/{}/{}{query}",
            label(target),
            call.segment()
        );
        let refused = send(&router, &path, &[], call.body()).await;
        let body = refused.json();

        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {body:?}",
            refused.status
        );
        assert_eq!(
            refused.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} with {body:?}",
            refused.error_code()
        );
        let carried = refused.carried_members();
        assert_eq!(
            carried,
            vec![("message".to_string(), json!(AGENT_ID_WITHOUT_ACCOUNT))],
            "case {case:?}: expected the message alone, got {carried:?}"
        );
    }
}

/// One request whose own members the walk finds at fault, as a row of the classified half.
struct MemberAtFault {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// The route and query the request is sent to.
    path: &'static str,
    /// The headers it carries beside the ones every case sends.
    headers: Vec<(&'static str, String)>,
    /// Its body.
    body: Value,
}

/// The other half of the rule: a refusal the request walk's own reading of a member found
/// still classifies it, so the same status and code carry `reason` — the two bodies differ
/// only in what the refusal knows about a member.
#[tokio::test]
async fn a_refusal_a_member_is_at_fault_for_still_classifies_it() {
    let router = emulator();

    // Rows differ along the class of the member-level failure: an absent `@required` member,
    // a value past a `@length` maximum, and a value under a `@length` minimum. A value outside
    // the one `@pattern` this input declares is not among them: that member is the `accountId`,
    // and every value outside its pattern names an account other than this one — a
    // cross-account call, which the access decision refuses ahead of the walk
    // (`tests/all/access_precedes_member_constraints.rs` holds that rule).
    let rows: Vec<MemberAtFault> = vec![
        MemberAtFault {
            case: "a-required-member-the-request-did-not-carry",
            path: "/runtimes/agentRuntimeProbe/commands?accountId=000000000000",
            headers: Vec::new(),
            body: json!({}),
        },
        MemberAtFault {
            case: "a-value-past-its-length-maximum",
            path: "/runtimes/agentRuntimeProbe/commands?accountId=000000000000",
            headers: vec![(SESSION_HEADER, "s".repeat(257))],
            body: json!({"command": "echo hello"}),
        },
        MemberAtFault {
            case: "a-value-under-its-length-minimum",
            path: "/runtimes/agentRuntimeProbe/commands?accountId=000000000000",
            headers: vec![(SESSION_HEADER, "too-short-for-a-session".to_string())],
            body: json!({"command": "echo hello"}),
        },
    ];

    for MemberAtFault {
        case,
        path,
        headers,
        body,
    } in rows
    {
        let carried: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let refused = send(&router, path, &carried, body).await;
        let answered = refused.json();

        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {answered:?}",
            refused.status
        );
        assert_eq!(
            refused.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} with {answered:?}",
            refused.error_code()
        );
        assert_eq!(
            answered.get("reason").and_then(Value::as_str),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the member-level classification, got {answered:?}"
        );
    }
}
