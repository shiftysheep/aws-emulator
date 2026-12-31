// SPDX-License-Identifier: CC0-1.0

//! WHICH IAM ACTION each model invocation of this plane is authorized against, driven over
//! the real wire path (a restJson1 request through the multi-service router into the mounted
//! service beside IAM and STS on one shared engine), so what is asserted is what a client
//! sees.
//!
//! THE RULE UNDER TEST: Amazon Bedrock takes IAM's authorization decision BEFORE it runs any
//! inference, against the model-invocation action the operation ITSELF performs on the
//! inference target the request named — the streaming invocations against
//! `bedrock:InvokeModelWithResponseStream` and the unary ones against `bedrock:InvokeModel`
//! (`smithy_query(query="doc",shape="ConverseStream")`: "This operation requires permission
//! for the `bedrock:InvokeModelWithResponseStream` action"; the same sentence on `Converse`,
//! `InvokeModel`, `InvokeModelWithResponseStream` and `StartAsyncInvoke` names the action
//! each performs). The two actions are therefore DISTINCT grants: a session holding one
//! reaches only the operations that perform it, and the others are refused with the modelled
//! `AccessDeniedException` (`@httpError(403)`) before anything is generated — so a refused
//! streaming call opens no event stream at all.
//!
//! The table spans what the rule generalises over: the OPERATION (the two conversational
//! surfaces, the two native invoke surfaces and the asynchronous submission — a unary and a
//! streaming member on each side), the GRANT in force (none, each of the two actions scoped
//! to the model invoked, each action scoped to ANOTHER model, every action of this service,
//! and an allow of everything beside an explicit deny), and the CREDENTIAL (an assumed-role
//! session, the account's own published key). The refusal's sentence is asserted whole, with
//! every part — principal, action, resource, reason — taken from the request and the stored
//! policy.
//!
//! The role, its policy and the session live in the IAM and STS stores of the SAME shared
//! engine — the stores those services' own handlers write — so the documents under test are
//! the ones `iam:PutRolePolicy` stores and the principal is the one
//! `sts:GetCallerIdentity` answers for the key the request signed with.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::EmulatedService;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::async_invoke_model_contract::{start_request, valid_model_input};
use crate::bedrock_runtime_inference::seed_output_buckets;

/// The Region every call below is signed for, which is the Region the resource a decision is
/// taken against is named in.
const REGION: &str = "us-east-1";

/// The account this emulator serves, as every ARN it emits carries it.
const ACCOUNT: &str = "000000000000";

/// The role the session is assumed from, and the session's own name.
const ROLE: &str = "bedrock-runtime-caller";
const SESSION: &str = "inference-session";

/// The name of the inline policy the role carries.
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The access key id of the assumed-role session the policy rows sign with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION01";

/// The access key id of the account's own published credential: a key neither STS nor IAM
/// holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The IAM action namespace of every Bedrock action.
const BEDROCK: &str = "bedrock";

/// The action a UNARY invocation performs, and the one a STREAMING invocation performs.
const INVOKE_MODEL: &str = "InvokeModel";
const INVOKE_MODEL_WITH_RESPONSE_STREAM: &str = "InvokeModelWithResponseStream";

/// The conversational and native-invoke model every row but the asynchronous one invokes: a
/// model offered for on-demand invocation that the Converse API serves and that streams.
const NOVA: &str = "amazon.nova-lite-v1:0";

/// A body the Amazon Nova family accepts as a native `InvokeModel` request.
const NOVA_BODY: &str = r#"{"messages":[{"role":"user","content":[{"text":"hi"}]}]}"#;

/// The model the asynchronous submission names: a video-generation model, which is the class
/// `StartAsyncInvoke` serves.
const ASYNC_MODEL: &str = "luma.ray-v2:0";

/// The media type an event-stream response carries — what a SERVED streaming invocation
/// answers, and what a refused one must not.
const EVENT_STREAM: &str = "application/vnd.amazon.eventstream";

/// One emulator: this service beside IAM and STS over ONE shared engine, so the policies and
/// the session the cases seed are the ones those services hold.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    // The asynchronous submission writes its output to an Amazon S3 location, so the bucket
    // its destination names has to exist for that row to be SERVED once IAM permits it —
    // seeded through the one helper this target's other suites seed it with.
    router.register_service(::service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    seed_output_buckets(&engine);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router, engine }
}

/// One HTTP exchange: what a client reads back.
struct Reply {
    status: u16,
    content_type: String,
    error: String,
    message: String,
    body: Vec<u8>,
}

impl Emulator {
    /// One data-plane call signed with `access_key_id`, which is what names the principal the
    /// request speaks for.
    async fn call_as(&self, access_key_id: &str, path: &str, body: &[u8]) -> Reply {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://bedrock-runtime.{REGION}.amazonaws.com{path}"))
            .header("host", format!("bedrock-runtime.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{BEDROCK}/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        let header = |name: &str| {
            parts
                .headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let payload: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let error = match header("x-amzn-errortype").is_empty() {
            false => header("x-amzn-errortype"),
            true => payload
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        };
        Reply {
            status: parts.status.as_u16(),
            content_type: header("content-type")
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase(),
            // The wire code may carry a shape id or a URL; only the shape's own name is read.
            error: error
                .rsplit(['#', '/'])
                .next()
                .unwrap_or_default()
                .to_string(),
            message: payload
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            body: body.to_vec(),
        }
    }
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{ROLE}/{SESSION}")
}

/// The ARN the account holds the role under, which is the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}")
}

/// The `foundation-model` ARN of `model_id` in the Region the calls are signed for: the
/// inference target a policy is written against, with the empty account field the modelled
/// identifier spells (`smithy_query(query="shape",shape="ConversationalModelId")`).
fn model_arn(model_id: &str) -> String {
    format!("arn:aws:{BEDROCK}:{REGION}::foundation-model/{model_id}")
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLEBEDROCKRUNTIME".to_string(),
            arn: role_arn.clone(),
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
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: ACCOUNT.to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Attach `document` to the role as its inline policy, replacing whatever it carried — what
/// `iam:PutRolePolicy` does. `None` takes every policy off it, as `iam:DeleteRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    match document {
        None => {
            store.role_inline_policies.remove(&iam::name_key(ROLE));
        }
        Some(document) => {
            store.role_inline_policies.insert(
                iam::name_key(ROLE),
                BTreeMap::from([(
                    iam::name_key(POLICY_NAME),
                    iam::InlinePolicy {
                        policy_name: POLICY_NAME.to_string(),
                        policy_document: document.to_string(),
                    },
                )]),
            );
        }
    }
}

/// One model invocation: the operation, the request that makes it, the action IAM is asked
/// about and the inference target the decision is taken against.
struct Invocation {
    case: &'static str,
    action: &'static str,
    path: String,
    body: Vec<u8>,
    resource: String,
}

/// Every class of model invocation this plane serves — a unary and a streaming member of the
/// conversational surface, of the native invoke surface, and the asynchronous submission.
fn invocations() -> Vec<Invocation> {
    let conversation =
        json!({ "messages": [{"role": "user", "content": [{"text": "Name one planet."}]}] });
    let async_input = valid_model_input(ASYNC_MODEL).expect("a published input for the model");
    vec![
        Invocation {
            case: "Converse",
            action: INVOKE_MODEL,
            path: format!("/model/{NOVA}/converse"),
            body: serde_json::to_vec(&conversation).expect("a serializable body"),
            resource: model_arn(NOVA),
        },
        Invocation {
            case: "ConverseStream",
            action: INVOKE_MODEL_WITH_RESPONSE_STREAM,
            path: format!("/model/{NOVA}/converse-stream"),
            body: serde_json::to_vec(&conversation).expect("a serializable body"),
            resource: model_arn(NOVA),
        },
        Invocation {
            case: "InvokeModel",
            action: INVOKE_MODEL,
            path: format!("/model/{NOVA}/invoke"),
            body: NOVA_BODY.as_bytes().to_vec(),
            resource: model_arn(NOVA),
        },
        Invocation {
            case: "InvokeModelWithResponseStream",
            action: INVOKE_MODEL_WITH_RESPONSE_STREAM,
            path: format!("/model/{NOVA}/invoke-with-response-stream"),
            body: NOVA_BODY.as_bytes().to_vec(),
            resource: model_arn(NOVA),
        },
        Invocation {
            case: "StartAsyncInvoke",
            action: INVOKE_MODEL,
            path: "/async-invoke".to_string(),
            body: serde_json::to_vec(&start_request(ASYNC_MODEL, async_input))
                .expect("a serializable body"),
            resource: model_arn(ASYNC_MODEL),
        },
    ]
}

/// The grant in force on the role while a row is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// No policy at all, so IAM's default deny stands.
    Nothing,
    /// `bedrock:InvokeModel` on the model the row invokes.
    UnaryOnTheModel,
    /// `bedrock:InvokeModelWithResponseStream` on the model the row invokes.
    StreamingOnTheModel,
    /// `bedrock:InvokeModel` on ANOTHER model, which covers no invocation of this one.
    UnaryOnAnotherModel,
    /// Every action of this service on every resource.
    EveryBedrockAction,
    /// An allow of everything beside an explicit deny of the action the row performs — the
    /// shape a scoped-down role carries.
    EverythingButAnExplicitDeny,
}

impl Grant {
    /// The document this grant is, written against `resource` and `action` — the model the
    /// row invokes and the action it performs.
    fn document(self, action: &str, resource: &str) -> Option<Value> {
        let allow = |named: &str, on: &str| {
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": format!("{BEDROCK}:{named}"), "Resource": on },
                ],
            })
        };
        match self {
            Self::Nothing => None,
            Self::UnaryOnTheModel => Some(allow(INVOKE_MODEL, resource)),
            Self::StreamingOnTheModel => Some(allow(INVOKE_MODEL_WITH_RESPONSE_STREAM, resource)),
            Self::UnaryOnAnotherModel => Some(allow(
                INVOKE_MODEL,
                &model_arn("meta.llama3-70b-instruct-v1:0"),
            )),
            Self::EveryBedrockAction => Some(allow("*", "*")),
            Self::EverythingButAnExplicitDeny => Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "*", "Resource": "*" },
                    {
                        "Effect": "Deny",
                        "Action": format!("{BEDROCK}:{action}"),
                        "Resource": "*",
                    },
                ],
            })),
        }
    }

    /// What IAM answers a row performing `action` under this grant.
    fn verdict(self, action: &str) -> Verdict {
        match self {
            Self::Nothing | Self::UnaryOnAnotherModel => Verdict::DefaultDeny,
            Self::UnaryOnTheModel if action == INVOKE_MODEL => Verdict::Served,
            Self::StreamingOnTheModel if action == INVOKE_MODEL_WITH_RESPONSE_STREAM => {
                Verdict::Served
            }
            Self::UnaryOnTheModel | Self::StreamingOnTheModel => Verdict::DefaultDeny,
            Self::EveryBedrockAction => Verdict::Served,
            Self::EverythingButAnExplicitDeny => Verdict::ExplicitDeny,
        }
    }
}

/// Which verdict a row expects, and — for a refusal — which of IAM's rules reached it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Served,
    DefaultDeny,
    ExplicitDeny,
}

impl Verdict {
    /// The clause IAM closes the refusal with.
    fn reason(self, action: &str) -> String {
        match self {
            Self::Served => String::new(),
            Self::DefaultDeny => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// The whole sentence an authorization refusal of this plane carries.
fn refusal(action: &str, resource: &str, verdict: Verdict) -> String {
    let action = format!("{BEDROCK}:{action}");
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} {}",
        session_arn(),
        verdict.reason(&action)
    )
}

/// RULE: every model invocation is authorized against the action IT performs on the inference
/// target it names, before anything is generated — so the two Bedrock invocation actions are
/// separate grants and a resource-scoped grant covers the model it names alone.
#[tokio::test]
async fn each_invocation_is_authorized_against_the_action_it_performs() {
    let emulator = emulator();
    given_session(&emulator.engine);

    let grants = [
        Grant::Nothing,
        Grant::UnaryOnTheModel,
        Grant::StreamingOnTheModel,
        Grant::UnaryOnAnotherModel,
        Grant::EveryBedrockAction,
        Grant::EverythingButAnExplicitDeny,
    ];
    for grant in grants {
        for invocation in invocations() {
            let case = format!("{} under {grant:?}", invocation.case);
            given_role_policy(
                &emulator.engine,
                grant
                    .document(invocation.action, &invocation.resource)
                    .as_ref(),
            );
            let reply = emulator
                .call_as(SESSION_KEY_ID, &invocation.path, &invocation.body)
                .await;
            let verdict = grant.verdict(invocation.action);
            if verdict == Verdict::Served {
                assert_eq!(
                    reply.status,
                    200,
                    "case {case:?}: expected the invocation to be served, got {} / {}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                );
                continue;
            }
            assert_eq!(
                reply.status, 403,
                "case {case:?}: expected the modelled 403, got {} / {}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
            assert_eq!(
                reply.error, "AccessDeniedException",
                "case {case:?}: expected AccessDeniedException, got {:?}",
                reply.error
            );
            assert_eq!(
                reply.message,
                refusal(invocation.action, &invocation.resource, verdict),
                "case {case:?}: expected IAM's refusal sentence, got {:?}",
                reply.message
            );
            // A refused streaming invocation opens no stream: the refusal is decided before
            // the response begins, so what a client reads is the error document and not one
            // frame of generation.
            assert_ne!(
                reply.content_type, EVENT_STREAM,
                "case {case:?}: a refused invocation must open no event stream, got {:?}",
                reply.content_type
            );
        }
    }
}

/// RULE: a grant of ONE of the two invocation actions reaches only the operations that
/// perform it — the least-privilege rollout the two actions exist to express.
#[tokio::test]
async fn a_session_granted_one_invocation_action_reaches_only_its_own_operations() {
    // (the action the role is granted, the operations it may then reach)
    let rows = [
        (INVOKE_MODEL, Grant::UnaryOnTheModel),
        (
            INVOKE_MODEL_WITH_RESPONSE_STREAM,
            Grant::StreamingOnTheModel,
        ),
    ];
    for (granted, grant) in rows {
        let emulator = emulator();
        given_session(&emulator.engine);
        for invocation in invocations() {
            let case = format!("{} granted only {BEDROCK}:{granted}", invocation.case);
            given_role_policy(
                &emulator.engine,
                grant
                    .document(invocation.action, &invocation.resource)
                    .as_ref(),
            );
            let reply = emulator
                .call_as(SESSION_KEY_ID, &invocation.path, &invocation.body)
                .await;
            let reachable = invocation.action == granted;
            assert_eq!(
                reply.status == 403,
                !reachable,
                "case {case:?}: expected reachable == {reachable}, got {} / {}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
        }
    }
}

/// RULE: the account's own published credential holds no IAM policies — the position AWS
/// account root credentials are in — so every invocation it makes is served, whatever the
/// role's policy says.
#[tokio::test]
async fn the_accounts_own_credential_is_not_bounded_by_the_roles_policy() {
    let emulator = emulator();
    given_session(&emulator.engine);
    // The strictest document the table carries, attached to the role the session assumes: it
    // bounds that session and says nothing about the account's own key.
    given_role_policy(
        &emulator.engine,
        Grant::EverythingButAnExplicitDeny
            .document(INVOKE_MODEL, &model_arn(NOVA))
            .as_ref(),
    );
    for invocation in invocations() {
        let reply = emulator
            .call_as(ACCOUNT_KEY_ID, &invocation.path, &invocation.body)
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: expected the account's own credential to be served, got {} / {}",
            invocation.case,
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
    }
}
