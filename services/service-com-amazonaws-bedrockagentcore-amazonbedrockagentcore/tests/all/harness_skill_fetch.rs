// SPDX-License-Identifier: CC0-1.0

//! The SKILL a harness invocation fetches from Amazon S3, and whose permission to fetch it is.
//!
//! THE RULE under test: a harness skill kept in Amazon S3 is FETCHED before the agent loop runs,
//! with the harness's own execution role — "the IAM role that provides permissions for the
//! harness to access Amazon Web Services services" — so the permissions in force on that role
//! decide whether the agent gets the skill at all, for EACH call the fetch makes: the listing of
//! the bucket the skill's URI names and the read of each object it reports. A call those
//! permissions do not allow is not made and no turn is composed as if the skill had been read:
//! the invocation is refused ON THE STREAM it opened, as the `runtimeClientError` member of
//! `InvokeHarnessStreamOutput` ("an error returned by the runtime container during agent
//! execution", source: `smithy_query(query="shape", shape="InvokeHarnessStreamOutput")`), framed
//! as the exception it is, and carrying the error Amazon S3 itself answered the refused call —
//! the operation called, the code and S3's own sentence naming the principal, the action and the
//! resource — rather than a sentence of the runtime's own. A fetch they allow is made, and what
//! the skill says is instruction the turn is composed over.
//!
//! Only what was ANSWERED withholds a fetch: a harness whose execution role this emulator's IAM
//! holds nothing under establishes nothing, so its invocation is served.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! with the AgentCore CONTROL plane (which owns harnesses), Amazon S3 (which holds the skill) and
//! IAM (which holds the role's permissions) mounted beside this service on ONE engine.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-west-2";

/// The bucket every skill in this suite stands in.
const BUCKET: &str = "agentcore-harness-skills";

/// The key the skill's instructions stand at, under the directory a skill URI names.
const SKILL_KEY: &str = "skills/harbor-lookout/SKILL.md";

/// The instructions that object holds — long enough that a turn composed over them is counted
/// differently from one composed without them.
const SKILL_TEXT: &str = "When asked about a harbour, state the berth, the draught and the \
                          tide window before anything else, and never guess a depth.";

/// The model every harness here runs with: an Amazon Bedrock model, the one provider this
/// emulator serves in process.
const MODEL_ID: &str = "amazon.nova-pro-v1:0";

/// The session every invocation runs in: `runtimeSessionId` is `@length(33..100)` with
/// `@pattern(^[a-zA-Z0-9][a-zA-Z0-9-_]*$)`.
const RUNTIME_SESSION: &str = "harness-skill-fetch-session-00000001";

/// The inline policy name every role here carries, as `iam:PutRolePolicy` stores one.
const POLICY_NAME: &str = "skill-grant";

/// The media type an event-stream answer travels under.
const EVENT_STREAM: &str = "application/vnd.amazon.eventstream";

/// This emulator: the data plane with the control plane, object storage and IAM beside it on one
/// shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn assembled() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// One request to an AgentCore plane, answering the status, the media type and the raw body.
    async fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> (u16, String, bytes::Bytes) {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://bedrock-agentcore.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                     bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let media = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (
            response.status().as_u16(),
            media,
            response.body().clone(),
        )
    }

    /// One JSON call to an AgentCore plane.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, _, raw) = self.send(method, path, &[], body).await;
        (status, serde_json::from_slice(&raw).unwrap_or(Value::Null))
    }

    /// One path-style request to object storage's own front door.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> u16 {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        self.router.dispatch(request).await.status().as_u16()
    }

    /// Stage the skill object, in a bucket object storage holds.
    async fn given_skill(&self) {
        let created = self
            .s3(
                "PUT",
                &format!("/{BUCKET}"),
                format!(
                    "<CreateBucketConfiguration \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                     <LocationConstraint>{REGION}</LocationConstraint>\
                     </CreateBucketConfiguration>"
                )
                .as_bytes(),
            )
            .await;
        assert!(
            created == 200 || created == 409,
            "seeding s3://{BUCKET}: expected 200 or 409 from CreateBucket, got {created}"
        );
        let stored = self
            .s3(
                "PUT",
                &format!("/{BUCKET}/{SKILL_KEY}"),
                SKILL_TEXT.as_bytes(),
            )
            .await;
        assert_eq!(
            stored, 200,
            "seeding s3://{BUCKET}/{SKILL_KEY}: expected 200 from PutObject, got {stored}"
        );
    }

    /// Record the role `name` as `iam:CreateRole` records it, with `document` as its one inline
    /// policy when the row attaches any, and hand back its ARN.
    fn given_role(&self, name: &str, document: Option<Value>) -> String {
        let role_arn = format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id());
        let store = iam::service_state(&*self.engine).expect("the IAM store of this engine");
        let mut store = store.lock();
        store.roles.insert(
            iam::name_key(name),
            Role {
                path: "/".to_string(),
                role_name: name.to_string(),
                role_id: format!("AROAPROBE{name}"),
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
        if let Some(document) = document {
            store.role_inline_policies.insert(
                iam::name_key(name),
                BTreeMap::from([(
                    iam::name_key(POLICY_NAME),
                    iam::InlinePolicy {
                        policy_name: POLICY_NAME.to_string(),
                        policy_document: document.to_string(),
                    },
                )]),
            );
        }
        role_arn
    }

    /// Create one harness running as `role_arn`, configured with `skills` when the row gives
    /// any, and hand back its `harnessArn`.
    async fn given_harness(&self, name: &str, role_arn: &str, skills: Option<Value>) -> String {
        let mut body = json!({
            "harnessName": name,
            "executionRoleArn": role_arn,
            "model": {"bedrockModelConfig": {"modelId": MODEL_ID}},
        });
        if let (Some(members), Some(skills)) = (body.as_object_mut(), skills) {
            members.insert("skills".to_string(), skills);
        }
        let (status, created) = self.call("POST", "/harnesses", Some(body)).await;
        assert_eq!(
            status, 201,
            "setup {name:?}: expected HTTP 201 from CreateHarness, got {status} with {created}"
        );
        created["harness"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup {name:?}: the create reports an ARN, got {created}"))
            .to_string()
    }

    /// `InvokeHarness` over one user turn, answering the frames of the stream it served.
    async fn invoke(&self, case: &str, harness_arn: &str, body: Value) -> Vec<Frame> {
        let uri = format!(
            "/harnesses/invoke?harnessArn={}",
            ::percent_encoding::utf8_percent_encode(
                harness_arn,
                ::percent_encoding::NON_ALPHANUMERIC
            )
        );
        let (status, media, raw) = self
            .send(
                "POST",
                &uri,
                &[(
                    "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id",
                    RUNTIME_SESSION,
                )],
                Some(body),
            )
            .await;
        assert_eq!(
            (status, media.as_str()),
            (200, EVENT_STREAM),
            "case {case:?}: expected an event-stream answer from InvokeHarness, got {status} \
             ({media:?}) with {:?}",
            String::from_utf8_lossy(&raw)
        );
        frames(case, &raw)
    }
}

/// One frame of a served stream: its `:message-type`, the member it carries, and its payload.
type Frame = (String, String, Value);

/// The frames of `body`, read the way an SDK's event-stream decoder reads them — which is what
/// tells an in-band EXCEPTION apart from an event of the turn.
fn frames(case: &str, body: &[u8]) -> Vec<Frame> {
    let mut buffer = bytes::Bytes::copy_from_slice(body);
    let mut decoded = Vec::new();
    while !buffer.is_empty() {
        let message = ::aws_smithy_eventstream::frame::read_message_from(&mut buffer)
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the body must decode as event-stream frames: {error}")
            });
        let header = |name: &str| {
            message
                .headers()
                .iter()
                .find(|header| header.name().as_str() == name)
                .map(|header| match header.value() {
                    ::aws_smithy_types::event_stream::HeaderValue::String(value) => {
                        value.as_str().to_string()
                    }
                    other => format!("{other:?}"),
                })
        };
        decoded.push((
            header(":message-type").unwrap_or_default(),
            header(":event-type")
                .or_else(|| header(":exception-type"))
                .unwrap_or_default(),
            serde_json::from_slice(message.payload()).unwrap_or(Value::Null),
        ));
    }
    decoded
}

/// The skill list naming the directory the staged object stands under.
fn staged_skill() -> Value {
    json!([{"s3": {"uri": format!("s3://{BUCKET}/skills/harbor-lookout/")}}])
}

/// The IAM actions the two calls a fetch makes are authorized for: the listing of the bucket the
/// skill's URI names, and the read of each object that listing reports.
const LIST_ACTION: &str = "s3:ListBucket";
const READ_ACTION: &str = "s3:GetObject";

/// The Amazon S3 operations those two calls are, as a relayed refusal names the call.
const LIST_OPERATION: &str = "ListObjectsV2";
const READ_OPERATION: &str = "GetObject";

/// The name of the session the runtime opens of the execution role to fetch a skill, which is
/// what a refusal of such a call names the principal by. Spelled out here rather than read off
/// the code under test.
const FETCH_SESSION: &str = "harness-skill-fetch";

/// A policy document stating `effect` about `actions` over the two resources the calls of a fetch
/// address: the bucket itself, which a listing is a call on, and every object under it.
fn policy_for(effect: &str, actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Action": actions,
            "Resource": [
                format!("arn:aws:s3:::{BUCKET}"),
                format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        }],
    })
}

/// A policy document stating `effect` about BOTH calls a fetch makes.
fn policy(effect: &str) -> Value {
    policy_for(effect, &[LIST_ACTION, READ_ACTION])
}

/// The sentence Amazon S3 answers a call the permissions in force withheld, as the runtime's own
/// client relays it: the operation that was called, the code the store answers such a call with,
/// and the store's own sentence naming the session the call was made as, the action it asked for
/// and the resource it addressed, closed by the clause stating which document withheld the grant.
/// Spelled out here rather than built from the code under test.
fn relayed(role_name: &str, operation: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "An error occurred (AccessDenied) when calling the {operation} operation: User: \
         arn:aws:sts::{}:assumed-role/{role_name}/{FETCH_SESSION} is not authorized to perform: \
         {action} on resource: \"{resource}\" {reason}",
        ::engine::emulator_account_id()
    )
}

/// IAM's own closing clauses: a request no policy allows falls to the implicit deny, and an
/// explicit deny in any policy overrides an allow ("Policy evaluation logic").
fn no_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}
const IDENTITY_EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// The one user turn every invocation here carries.
fn said() -> Value {
    json!({"messages": [{"role": "user", "content": [{"text": "which berth is free?"}]}]})
}

/// The `runtimeClientError` the stream carried, if any: the exception frame's message.
fn refusal(frames: &[Frame]) -> Option<String> {
    frames
        .iter()
        .find(|(message_type, member, _)| {
            message_type == "exception" && member == "runtimeClientError"
        })
        .map(|(_, _, payload)| payload["message"].as_str().unwrap_or_default().to_string())
}

/// The input tokens the served turn accounted for, off its `metadata` event.
fn input_tokens(case: &str, frames: &[Frame]) -> i64 {
    frames
        .iter()
        .find(|(_, member, _)| member == "metadata")
        .and_then(|(_, _, payload)| payload["usage"]["inputTokens"].as_i64())
        .unwrap_or_else(|| panic!("case {case:?}: a served turn reports its token usage"))
}

/// RULE: the fetch of a harness skill kept in Amazon S3 is decided against the permissions in
/// force on the harness's execution role — the role's own documents and the bucket's policy
/// weighed together — for EACH call the fetch makes: the listing of the bucket the skill's URI
/// names and the read of each object it reports. An invocation a call of the fetch is withheld
/// for is refused on the stream as `runtimeClientError`, carrying the error Amazon S3 itself
/// answered that call — the operation called, the code and S3's own sentence naming the session,
/// the action and the resource — rather than a sentence of the runtime's own, and no turn is
/// served.
///
/// The rows span what the rule generalises over: what the role's documents say about each call
/// (an allow, an explicit deny, nothing at all), WHICH of the two calls the permissions withhold,
/// whether this emulator's IAM holds the role at all, and whether the skill is configured on the
/// harness or declared by the invocation.
#[tokio::test]
async fn a_skill_the_execution_role_may_not_fetch_refuses_the_invocation() {
    let emulator = Emulator::assembled();
    emulator.given_skill().await;

    let bucket_resource = format!("arn:aws:s3:::{BUCKET}");
    let object_resource = format!("arn:aws:s3:::{BUCKET}/{SKILL_KEY}");

    // One row: the harness it drives and what the invocation must answer.
    struct Row {
        case: &'static str,
        /// The role's one inline policy, when the row attaches any.
        document: Option<Value>,
        /// Whether this emulator's IAM holds the role at all.
        held: bool,
        /// Whether the skill is the invocation's own rather than the harness's.
        declared: bool,
        /// The call the permissions withhold — none for a fetch they allow.
        withheld: Option<Withheld>,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "a role allowed both calls of the fetch",
            document: Some(policy("Allow")),
            held: true,
            declared: false,
            withheld: None,
        },
        Row {
            case: "a role whose documents explicitly deny both calls",
            document: Some(policy("Deny")),
            held: true,
            declared: false,
            withheld: Some(Withheld {
                operation: LIST_OPERATION,
                action: LIST_ACTION,
                resource: bucket_resource.clone(),
                reason: IDENTITY_EXPLICIT_DENY.to_string(),
            }),
        },
        Row {
            case: "a role no document allows either call to",
            document: None,
            held: true,
            declared: false,
            withheld: Some(Withheld {
                operation: LIST_OPERATION,
                action: LIST_ACTION,
                resource: bucket_resource.clone(),
                reason: no_policy_allows(LIST_ACTION),
            }),
        },
        Row {
            case: "a role allowed to read the objects but not to list the bucket",
            document: Some(policy_for("Allow", &[READ_ACTION])),
            held: true,
            declared: false,
            withheld: Some(Withheld {
                operation: LIST_OPERATION,
                action: LIST_ACTION,
                resource: bucket_resource.clone(),
                reason: no_policy_allows(LIST_ACTION),
            }),
        },
        Row {
            case: "a role allowed to list the bucket but not to read its objects",
            document: Some(policy_for("Allow", &[LIST_ACTION])),
            held: true,
            declared: false,
            withheld: Some(Withheld {
                operation: READ_OPERATION,
                action: READ_ACTION,
                resource: object_resource.clone(),
                reason: no_policy_allows(READ_ACTION),
            }),
        },
        Row {
            case: "a role this emulator's IAM holds nothing under",
            document: None,
            held: false,
            declared: false,
            withheld: None,
        },
        Row {
            case: "the invocation's own skill, under a role denied both calls",
            document: Some(policy("Deny")),
            held: true,
            declared: true,
            withheld: Some(Withheld {
                operation: LIST_OPERATION,
                action: LIST_ACTION,
                resource: bucket_resource.clone(),
                reason: IDENTITY_EXPLICIT_DENY.to_string(),
            }),
        },
        Row {
            case: "the invocation's own skill, under a role allowed both calls",
            document: Some(policy("Allow")),
            held: true,
            declared: true,
            withheld: None,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let (case, declared) = (row.case, row.declared);
        let name = format!("harness-skill-role-{index}");
        let role_arn = match row.held {
            true => emulator.given_role(&name, row.document),
            // A role ARN of this account that IAM holds no record of: nothing about it is
            // established, so nothing is withheld.
            false => format!(
                "arn:aws:iam::{}:role/{name}",
                ::engine::emulator_account_id()
            ),
        };
        let configured = (!declared).then(staged_skill);
        let harness_arn = emulator
            .given_harness(&format!("harnessSkill{index}"), &role_arn, configured)
            .await;
        let mut body = said();
        if declared {
            body["skills"] = staged_skill();
        }
        let served = emulator.invoke(case, &harness_arn, body).await;
        let refused = refusal(&served);
        if let Some(withheld) = row.withheld {
            let expected = relayed(
                &name,
                withheld.operation,
                withheld.action,
                &withheld.resource,
                &withheld.reason,
            );
            assert_eq!(
                refused.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the invocation to be refused with {expected:?}, got \
                 {served:?}"
            );
            assert!(
                !served
                    .iter()
                    .any(|(_, member, _)| member == "messageStart" || member == "metadata"),
                "case {case:?}: a withheld fetch serves no turn, got {served:?}"
            );
        } else {
            assert_eq!(
                refused, None,
                "case {case:?}: expected a served turn, got the refusal {refused:?}"
            );
            assert!(
                served.iter().any(|(_, member, _)| member == "metadata"),
                "case {case:?}: a served turn closes with its metadata, got {served:?}"
            );
        }
    }
}

/// The call of a fetch the permissions in force withhold, and what Amazon S3 answers about it.
struct Withheld {
    operation: &'static str,
    action: &'static str,
    resource: String,
    reason: String,
}

/// RULE: a skill the fetch DID read is instruction the turn is composed over, so an invocation
/// whose harness carries a skill accounts for more input than the same invocation whose harness
/// carries none — the fetched bytes really reach the prompt rather than being read and dropped.
#[tokio::test]
async fn a_fetched_skill_is_instruction_the_turn_is_composed_over() {
    let emulator = Emulator::assembled();
    emulator.given_skill().await;
    let role_arn = emulator.given_role("harness-skill-counted", Some(policy("Allow")));

    let without = emulator
        .given_harness("harnessSkillNone", &role_arn, None)
        .await;
    let with = emulator
        .given_harness("harnessSkillOne", &role_arn, Some(staged_skill()))
        .await;

    let bare = emulator
        .invoke("a harness carrying no skill", &without, said())
        .await;
    let skilled = emulator
        .invoke("a harness carrying one fetched skill", &with, said())
        .await;

    let bare_tokens = input_tokens("a harness carrying no skill", &bare);
    let skilled_tokens = input_tokens("a harness carrying one fetched skill", &skilled);
    assert!(
        skilled_tokens > bare_tokens,
        "case \"a harness carrying one fetched skill\": expected the fetched instructions to be \
         counted with the prompt (more than {bare_tokens} input tokens), got {skilled_tokens}"
    );
}
