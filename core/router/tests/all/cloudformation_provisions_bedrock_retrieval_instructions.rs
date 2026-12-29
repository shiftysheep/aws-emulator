// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack may declare an `AWS::Bedrock::RetrievalInstruction`, and a stack that
//! reports `CREATE_COMPLETE` has really created the instruction in Amazon Bedrock Agent's
//! build-time control plane under the identity THAT service minted.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is a type a template may
//! declare — the `Template format error: Unrecognized resource types: [<types>]` refusal is
//! reserved for a type CloudFormation does not publish — and a stack creates, changes, replaces
//! and deletes each resource it declares by calling the OWNING service's own API, reporting back
//! the identifiers that service assigned.** Two crates have to agree for that to hold
//! (CloudFormation submits the template and makes the calls, Amazon Bedrock Agent serves them),
//! so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: the template spelling (JSON with
//! long-form intrinsics, YAML with the short-form tags), which published return value the output
//! reads back (`Ref`, `Fn::GetAtt RetrievalInstructionArn`,
//! `Fn::GetAtt RetrievalInstructionId`), which fields of the instruction content the declaration
//! carries, whether it states a name at all, whether it carries a description and the type's own
//! `Tags`, and how many instructions one stack declares.
//!
//! The other halves of the same rule are tables of their own: a changed declaration reaches the
//! instruction IN PLACE through that service's own update, a RENAMED instruction is replaced and
//! the one it replaced is taken away, a declaration whose instruction content carries no field at
//! all fails the resource with that service's own refusal and rolls the stack back, deleting the
//! stack deletes the instructions it created, and a type CloudFormation really does not publish
//! is still refused at submission.
//!
//! Every wait here is a wait for a CONDITION — the stack's own status, or the owning service's
//! own answer about an instruction — under a deadline generous enough that a loaded host cannot
//! decide the outcome; nothing asserts how long a step took.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

use crate::cloudformation_query_wire::cloudformation;
use crate::query_wire::{elements, opt_element, outputs_of};

/// The Region every request here is signed for, and so the Region the stacks and the
/// instructions belong to. The CloudFormation caller this suite shares signs for it
/// ([`crate::cloudformation_query_wire::REGION`]), so the Bedrock calls name the same one.
const REGION: &str = crate::cloudformation_query_wire::REGION;

/// The signing name the whole Bedrock family shares; the route decides which member serves a
/// request.
const BEDROCK: &str = "bedrock";

/// The type under test, and a type of the SAME namespace that CloudFormation publishes no
/// resource type for — the control for the refusal the issue's template was answered with.
const INSTRUCTION_TYPE: &str = "AWS::Bedrock::RetrievalInstruction";
const UNPUBLISHED_TYPE: &str = "AWS::Bedrock::NotARetrievalInstruction";

/// The refusal a template declaring a type CloudFormation does not publish is answered with,
/// and the wire error code it carries.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";
const VALIDATION_ERROR: &str = "ValidationError";

/// The `RetrievalInstructionStatus` an instruction can be resolved in, and the
/// `RetrievalInstructionLastTransitionStatus` values a settled create and a settled update rest
/// in (`smithy_query(query="shape",shape="RetrievalInstructionStatus,\
/// RetrievalInstructionLastTransitionStatus")`).
const ACTIVE: &str = "ACTIVE";
const CREATE_SUCCESSFUL: &str = "CREATE_SUCCESSFUL";
const UPDATE_SUCCESSFUL: &str = "UPDATE_SUCCESSFUL";

/// How long this suite is willing to wait for a stack operation or a resource read to settle,
/// and how often it looks again. Generous: a deployment converges over as many clock-owed
/// transitions as it has dependency levels, and the suite waits for the CONDITION rather than
/// for a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One call on the Bedrock Agent build-time plane's own restJson1 wire.
async fn bedrock(router: &MultiServiceRouter, method: &str, path: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("{BEDROCK}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(BEDROCK))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `GetRetrievalInstruction` on one `retrievalInstructionId`
/// (`GET /retrievalinstructions/{retrievalInstructionId}`).
async fn get_instruction(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    bedrock(router, "GET", &format!("/retrievalinstructions/{id}")).await
}

/// Every instruction the account holds, as `ListRetrievalInstructions` reports them.
async fn list_instructions(router: &MultiServiceRouter) -> Vec<Value> {
    let (status, listed) = bedrock(router, "GET", "/retrievalinstructions/").await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListRetrievalInstructions, got {status} with {listed}"
    );
    listed
        .get("retrievalInstructionSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The id inside a retrieval instruction's ARN, which is the label every call on one binds:
/// `RetrievalInstructionArn` is `…:retrieval-instruction/<id>`.
fn id_in(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, id)| id)
}

/// Whether `arn` has the form the modelled `RetrievalInstructionArn` fixes: the `bedrock`
/// namespace, this Region, a twelve-digit account and a ten-character `[a-z0-9]` id under
/// `retrieval-instruction/`.
fn is_instruction_arn(arn: &str) -> bool {
    let Some(rest) = arn.strip_prefix(&format!("arn:aws:bedrock:{REGION}:")) else {
        return false;
    };
    let Some((account, id)) = rest.split_once(":retrieval-instruction/") else {
        return false;
    };
    account.len() == 12
        && account.bytes().all(|byte| byte.is_ascii_digit())
        && id.len() == 10
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// The `DescribeStacks` answer once the stack rests in a status that is not in progress — or
/// once it is GONE, which a completed delete leaves it — or the last one read when the deadline
/// passes. Waits for the CONDITION, looking again until the stack has settled.
async fn settled_stack(router: &MultiServiceRouter, stack_name: &str) -> (u16, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        let settled = status != 200
            || opt_element(&body, "StackStatus")
                .is_some_and(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if settled || Instant::now() >= deadline {
            return (status, body);
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Whether Amazon Bedrock Agent has stopped holding the instruction `id`, waited out as the
/// CONDITION it is.
async fn gone(router: &MultiServiceRouter, id: &str) -> bool {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        if get_instruction(router, id).await.0 == 404 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Every `ResourceStatusReason` a stack has recorded, which is what a failed deployment has to
/// say for itself.
async fn failure_reasons(router: &MultiServiceRouter, stack_name: &str) -> Vec<String> {
    let (_, events) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    elements(&events, "ResourceStatusReason")
}

/// Submit a template and answer the stack's settled `DescribeStacks` body, asserting the body
/// was ADMITTED: a type Amazon Web Services publishes is never refused as an unrecognised one.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: a template declaring {INSTRUCTION_TYPE} must not be refused as an \
         unrecognized type, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    settled_stack(router, stack_name).await.1
}

/// Submit a changed template for a stack that exists and answer its settled `DescribeStacks`
/// body.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "UpdateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    settled_stack(router, stack_name).await.1
}

/// The status the last `DescribeStacks` body reports.
fn stack_status(body: &str) -> String {
    opt_element(body, "StackStatus").unwrap_or_default()
}

/// One instruction content document in the TEMPLATE's spelling: every field is the member of the
/// modelled `RetrievalInstructionContent` with an upper-cased initial
/// (`smithy_query(query="shape",shape="RetrievalInstructionContent")`).
fn instruction(guidance: &str) -> Value {
    json!({
        "RetrievalGuidance": guidance,
        "Persona": "A support assistant answering in the customer's language.",
        "AnswerFormat": "Short paragraphs, each citing its source.",
        "AnswerPolicy": "Answer only from the retrieved passages.",
    })
}

/// What a row expects of ONE instruction the stack declares.
struct Declared {
    /// The output key whose value is the ARN Amazon Bedrock Agent minted.
    arn_output: &'static str,
    /// The output key whose value is the id that service minted, where the row reads one.
    id_output: Option<&'static str>,
    /// The name the declaration asked for, or `None` where it left the name to CloudFormation.
    name: Option<&'static str>,
    /// The `retrievalGuidance` field the declared content carries, which the stored instruction
    /// has to serve.
    guidance: &'static str,
    /// The description the declaration asked for, where it states one.
    description: Option<&'static str>,
}

/// One row: a template and the instructions it declares.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    declared: Vec<Declared>,
}

fn rows() -> Vec<Row> {
    vec![
        // One named instruction with every content field and a description, in JSON with
        // long-form intrinsics, publishing its ARN through `Ref` and the id that service minted
        // through `Fn::GetAtt`.
        Row {
            case: "a named instruction, Ref and GetAtt id read back, JSON",
            stack_name: "bedrock-retrieval-instruction-json",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Guide": {
                        "Type": INSTRUCTION_TYPE,
                        "Properties": {
                            "Name": "cfn-guide-one",
                            "Description": "The instruction this stack deploys.",
                            "Instruction": instruction("Break the question into claims."),
                        },
                    },
                },
                "Outputs": {
                    "GuideRef": {"Value": {"Ref": "Guide"}},
                    "GuideId": {
                        "Value": {"Fn::GetAtt": ["Guide", "RetrievalInstructionId"]}
                    },
                },
            })
            .to_string(),
            declared: vec![Declared {
                arn_output: "GuideRef",
                id_output: Some("GuideId"),
                name: Some("cfn-guide-one"),
                guidance: "Break the question into claims.",
                description: Some("The instruction this stack deploys."),
            }],
        },
        // The name left to CloudFormation, ONE content field, no description, the type's own
        // `Tags`, in YAML with the short-form tags — and the ARN read through
        // `Fn::GetAtt RetrievalInstructionArn` rather than through `Ref`.
        Row {
            case: "an unnamed instruction with one field and tags, GetAtt ARN, YAML",
            stack_name: "bedrock-retrieval-instruction-yaml",
            template: "\
Resources:
  Guide:
    Type: AWS::Bedrock::RetrievalInstruction
    Properties:
      Instruction:
        Persona: A terse analyst.
      Tags:
        team: platform
Outputs:
  GuideArn:
    Value: !GetAtt Guide.RetrievalInstructionArn
"
            .to_string(),
            declared: vec![Declared {
                arn_output: "GuideArn",
                id_output: None,
                name: None,
                guidance: "",
                description: None,
            }],
        },
        // TWO instructions in one stack, so the rule holds for a stack declaring more than one
        // of the type.
        Row {
            case: "two instructions in one stack",
            stack_name: "bedrock-retrieval-instruction-pair",
            template: json!({
                "Resources": {
                    "First": {
                        "Type": INSTRUCTION_TYPE,
                        "Properties": {
                            "Name": "cfn-guide-first",
                            "Instruction": instruction("Prefer the newest passage."),
                        },
                    },
                    "Second": {
                        "Type": INSTRUCTION_TYPE,
                        "Properties": {
                            "Name": "cfn-guide-second",
                            "Description": "The second instruction.",
                            "Instruction": instruction("Prefer the shortest passage."),
                        },
                    },
                },
                "Outputs": {
                    "FirstArn": {
                        "Value": {"Fn::GetAtt": ["First", "RetrievalInstructionArn"]}
                    },
                    "FirstId": {"Value": {"Fn::GetAtt": ["First", "RetrievalInstructionId"]}},
                    "SecondArn": {"Value": {"Ref": "Second"}},
                },
            })
            .to_string(),
            declared: vec![
                Declared {
                    arn_output: "FirstArn",
                    id_output: Some("FirstId"),
                    name: Some("cfn-guide-first"),
                    guidance: "Prefer the newest passage.",
                    description: None,
                },
                Declared {
                    arn_output: "SecondArn",
                    id_output: None,
                    name: Some("cfn-guide-second"),
                    guidance: "Prefer the shortest passage.",
                    description: Some("The second instruction."),
                },
            ],
        },
    ]
}

#[tokio::test]
async fn a_stack_creates_the_retrieval_instructions_it_declares() {
    for row in rows() {
        let case = row.case;
        let router = build_router();

        let deployed = create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert_eq!(
            stack_status(&deployed),
            "CREATE_COMPLETE",
            "case {case:?}: a stack declaring {INSTRUCTION_TYPE} must reach CREATE_COMPLETE, got \
             {deployed} with reasons {:?}",
            failure_reasons(&router, row.stack_name).await
        );

        let outputs = outputs_of(&deployed);
        let mut published = Vec::new();
        for declared in &row.declared {
            let arn = outputs
                .get(declared.arn_output)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no {:?} output in {deployed}",
                        declared.arn_output
                    )
                })
                .clone();
            assert!(
                is_instruction_arn(&arn),
                "case {case:?}: expected the ARN Amazon Bedrock Agent mints, got {arn:?}"
            );

            // The handle the stack published resolves in the service that OWNS the instruction,
            // and what that service holds is what the declaration asked for.
            let (status, held) = get_instruction(&router, id_in(&arn)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetRetrievalInstruction on the published {arn:?} must answer 200, \
                 got {status} with {held}"
            );
            assert_eq!(
                held.get("retrievalInstructionArn").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case:?}: the ARN the stack published must be the one that service reports, \
                 got {held}"
            );
            if let Some(name) = declared.name {
                assert_eq!(
                    held.get("name").and_then(Value::as_str),
                    Some(name),
                    "case {case:?}: the instruction must carry the declared name, got {held}"
                );
            } else {
                // A declaration stating no name is created under the one CloudFormation
                // generated for it, which carries the stack and the logical id.
                let generated = held
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    generated.contains("Guide"),
                    "case {case:?}: expected a generated name naming the logical id, got \
                     {generated:?}"
                );
            }
            assert_eq!(
                held.get("description").and_then(Value::as_str),
                declared.description,
                "case {case:?}: the instruction must carry the declared description, got {held}"
            );
            // The create's content review is what makes an instruction resolvable, and the stack
            // reports the resource created only once that service has reported it settled.
            assert_eq!(
                held.get("status").and_then(Value::as_str),
                Some(ACTIVE),
                "case {case:?}: a created instruction must be {ACTIVE}, got {held}"
            );
            assert_eq!(
                held.get("lastTransitionStatus").and_then(Value::as_str),
                Some(CREATE_SUCCESSFUL),
                "case {case:?}: a settled create reports {CREATE_SUCCESSFUL}, got {held}"
            );
            if !declared.guidance.is_empty() {
                assert_eq!(
                    held.get("instruction")
                        .and_then(|content| content.get("retrievalGuidance"))
                        .and_then(Value::as_str),
                    Some(declared.guidance),
                    "case {case:?}: the instruction must serve the declared content, got {held}"
                );
            }

            // The id the stack publishes is the one that service minted, not a value
            // CloudFormation decided.
            if let Some(id_output) = declared.id_output {
                let published_id = outputs.get(id_output).unwrap_or_else(|| {
                    panic!("case {case:?}: no {id_output:?} output in {deployed}")
                });
                assert_eq!(
                    held.get("retrievalInstructionId").and_then(Value::as_str),
                    Some(published_id.as_str()),
                    "case {case:?}: the id the stack published must be the one that service \
                     reports, got {held}"
                );
            }
            published.push(arn);
        }

        // Deleting the stack deletes the instructions it created: the owning service no longer
        // holds one.
        let (status, body) =
            cloudformation(&router, "DeleteStack", &[("StackName", row.stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
        );
        let after = settled_stack(&router, row.stack_name).await.1;
        assert!(
            after.contains("DELETE_COMPLETE") || after.contains("does not exist"),
            "case {case:?}: a deleted stack reports DELETE_COMPLETE or no longer resolves, got \
             {after}"
        );
        for arn in published {
            assert!(
                gone(&router, id_in(&arn)).await,
                "case {case:?}: the instruction {arn:?} the stack created must be gone once the \
                 stack is deleted"
            );
        }
        assert!(
            list_instructions(&router).await.is_empty(),
            "case {case:?}: a deleted stack must leave the account holding no instruction"
        );
    }
}

/// The template one row of the in-place table deploys, and then re-deploys with the content,
/// the description and the tags the row changes to.
fn revisable(name: &str, guidance: &str, description: &str, tags: Value) -> String {
    json!({
        "Resources": {
            "Guide": {
                "Type": INSTRUCTION_TYPE,
                "Properties": {
                    "Name": name,
                    "Description": description,
                    "Instruction": instruction(guidance),
                    "Tags": tags,
                },
            },
        },
        "Outputs": {
            "GuideRef": {"Value": {"Ref": "Guide"}},
            "GuideId": {"Value": {"Fn::GetAtt": ["Guide", "RetrievalInstructionId"]}},
        },
    })
    .to_string()
}

/// The tags Amazon Bedrock Agent holds for the instruction `arn` names, as
/// `ListTagsForResource` reports them.
async fn held_tags(router: &MultiServiceRouter, arn: &str) -> Value {
    let label = arn.replace('%', "%25").replace(':', "%3A").replace('/', "%2F");
    let (status, answered) = bedrock(router, "GET", &format!("/tags/{label}")).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource, got {status} with {answered}"
    );
    answered.get("tags").cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_changed_declaration_reaches_the_instruction_in_place() {
    // The rows differ along WHAT the revision changes: the content alone, the description alone,
    // both at once, and the type's own `Tags` — which no member of
    // `UpdateRetrievalInstruction` carries, so they reach the instruction through that service's
    // own tagging calls instead.
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "the content alone",
            "Rank by recency.",
            "The first cut.",
            json!({"team": "platform"}),
        ),
        (
            "the description alone",
            "Break the question into claims.",
            "The description this revision states.",
            json!({"team": "platform"}),
        ),
        (
            "both members",
            "Rank by authority.",
            "Both changed.",
            json!({"team": "platform"}),
        ),
        (
            "the tags alone",
            "Break the question into claims.",
            "The first cut.",
            json!({"team": "search", "tier": "gold"}),
        ),
    ];
    for (case, guidance, description, tags) in rows {
        let router = build_router();
        let stack = "bedrock-retrieval-instruction-revised";

        let deployed = create_and_settle(
            &router,
            case,
            stack,
            &revisable(
                "cfn-guide-revised",
                "Break the question into claims.",
                "The first cut.",
                json!({"team": "platform"}),
            ),
        )
        .await;
        assert_eq!(
            stack_status(&deployed),
            "CREATE_COMPLETE",
            "case {case:?}: expected CREATE_COMPLETE, got {deployed}"
        );
        let created = outputs_of(&deployed);
        let created_arn = created
            .get("GuideRef")
            .unwrap_or_else(|| panic!("case {case:?}: no GuideRef output in {deployed}"))
            .clone();

        let updated = update_and_settle(
            &router,
            case,
            stack,
            &revisable("cfn-guide-revised", guidance, description, tags.clone()),
        )
        .await;
        assert_eq!(
            stack_status(&updated),
            "UPDATE_COMPLETE",
            "case {case:?}: a change this stack can apply must leave the stack UPDATE_COMPLETE, \
             got {updated} with reasons {:?}",
            failure_reasons(&router, stack).await
        );

        // The instruction keeps the identity that service minted: an update is not a
        // replacement.
        assert_eq!(
            outputs_of(&updated).get("GuideRef"),
            Some(&created_arn),
            "case {case:?}: the instruction must keep the ARN that service minted, got {updated}"
        );
        let (status, held) = get_instruction(&router, id_in(&created_arn)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the instruction must still resolve, got {status} with {held}"
        );
        assert_eq!(
            held.get("instruction")
                .and_then(|content| content.get("retrievalGuidance"))
                .and_then(Value::as_str),
            Some(*guidance),
            "case {case:?}: the instruction must serve the re-declared content, got {held}"
        );
        assert_eq!(
            held.get("description").and_then(Value::as_str),
            Some(*description),
            "case {case:?}: the instruction must carry the re-declared description, got {held}"
        );
        assert_eq!(
            held.get("lastTransitionStatus").and_then(Value::as_str),
            Some(UPDATE_SUCCESSFUL),
            "case {case:?}: a settled update reports {UPDATE_SUCCESSFUL}, got {held}"
        );
        // The tags the revision declares are the ones the instruction ends up carrying: a key it
        // no longer declares comes off, and one it re-values is re-valued.
        let reported = held_tags(&router, &created_arn).await;
        for (key, value) in tags.as_object().expect("a declared tag map") {
            assert_eq!(
                reported.get(key),
                Some(value),
                "case {case:?}: expected the instruction to carry the declared tag {key:?}, got \
                 {reported}"
            );
        }
        for key in ["team", "tier"] {
            if tags.get(key).is_none() {
                assert!(
                    reported.get(key).is_none(),
                    "case {case:?}: expected the tag {key:?} the revision no longer declares to \
                     be gone, got {reported}"
                );
            }
        }
        // ...and the account holds ONE instruction, not a second one beside it.
        assert_eq!(
            list_instructions(&router).await.len(),
            1,
            "case {case:?}: an in-place change must leave one instruction in the account"
        );
    }
}

#[tokio::test]
async fn a_renamed_instruction_is_replaced_and_the_one_it_replaced_is_taken_away() {
    let router = build_router();
    let case = "a declaration that renames the instruction";
    let stack = "bedrock-retrieval-instruction-renamed";

    // `UpdateRetrievalInstruction` takes no name at all, so the name is create-only: a
    // declaration stating another one asks for a DIFFERENT instruction.
    let deployed = create_and_settle(
        &router,
        case,
        stack,
        &revisable(
            "cfn-guide-before",
            "Rank by recency.",
            "The first cut.",
            json!({"team": "platform"}),
        ),
    )
    .await;
    assert_eq!(
        stack_status(&deployed),
        "CREATE_COMPLETE",
        "case {case:?}: expected CREATE_COMPLETE, got {deployed}"
    );
    let before = outputs_of(&deployed)
        .get("GuideRef")
        .unwrap_or_else(|| panic!("case {case:?}: no GuideRef output in {deployed}"))
        .clone();

    let updated = update_and_settle(
        &router,
        case,
        stack,
        &revisable(
            "cfn-guide-after",
            "Rank by recency.",
            "The first cut.",
            json!({"team": "platform"}),
        ),
    )
    .await;
    assert_eq!(
        stack_status(&updated),
        "UPDATE_COMPLETE",
        "case {case:?}: a renamed instruction must leave the stack UPDATE_COMPLETE, got {updated} \
         with reasons {:?}",
        failure_reasons(&router, stack).await
    );

    let after = outputs_of(&updated)
        .get("GuideRef")
        .unwrap_or_else(|| panic!("case {case:?}: no GuideRef output in {updated}"))
        .clone();
    assert_ne!(
        after, before,
        "case {case:?}: a renamed instruction is a different resource, so the stack must publish \
         a new identity"
    );
    let (status, replacement) = get_instruction(&router, id_in(&after)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the replacement must resolve, got {status} with {replacement}"
    );
    assert_eq!(
        replacement.get("name").and_then(Value::as_str),
        Some("cfn-guide-after"),
        "case {case:?}: the replacement must carry the name the revision states, got \
         {replacement}"
    );
    assert!(
        gone(&router, id_in(&before)).await,
        "case {case:?}: the instruction the replacement replaced must be taken away"
    );
    assert_eq!(
        list_instructions(&router).await.len(),
        1,
        "case {case:?}: a replacement must leave exactly the instruction that replaced the old one"
    );
}

#[tokio::test]
async fn a_declaration_amazon_bedrock_refuses_rolls_the_stack_back() {
    let router = build_router();
    let case = "an instruction content carrying no field at all";
    let stack = "bedrock-retrieval-instruction-refused";

    // `RetrievalInstructionContent` is documented "Every field is optional; at least one must be
    // present" (`smithy_query(query="shape",shape="RetrievalInstructionContent")`), so a content
    // object carrying none is one that service refuses — and the refusal is the resource's, not
    // the template's.
    let template = json!({
        "Resources": {
            "Guide": {
                "Type": INSTRUCTION_TYPE,
                "Properties": {"Name": "cfn-guide-refused", "Instruction": {}},
            },
        },
    })
    .to_string();

    let rolled_back = create_and_settle(&router, case, stack, &template).await;
    assert_eq!(
        stack_status(&rolled_back),
        "ROLLBACK_COMPLETE",
        "case {case:?}: a stack whose only resource that service refuses must end \
         ROLLBACK_COMPLETE, got {rolled_back}"
    );

    // The failure is reported on the RESOURCE, and the reason is the owning service's own
    // diagnostic: it names the member and the fields it may be supplied from.
    let (status, events) =
        cloudformation(&router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {events}"
    );
    assert!(
        elements(&events, "ResourceStatus").contains(&"CREATE_FAILED".to_string()),
        "case {case:?}: expected a CREATE_FAILED resource event, got {events}"
    );
    let reasons = elements(&events, "ResourceStatusReason");
    assert!(
        reasons.iter().any(|reason| {
            reason.contains("instruction must supply at least one non-empty field")
                && reason.contains("retrievalGuidance")
                // ...inside the diagnostic that service's own SDK appends, which names the
                // service, the call it refused and the error it answered.
                && reason.contains(
                    "(Service: Bedrock Agent; Operation: CreateRetrievalInstruction; \
                     Status Code: 400; Error Code: ValidationException;",
                )
        }),
        "case {case:?}: expected a failure reason naming the member that service refused and the \
         fields it admits, got {reasons:?}"
    );

    // And nothing was left behind: the account holds no instruction at all.
    let held = list_instructions(&router).await;
    assert!(
        held.is_empty(),
        "case {case:?}: a rolled-back stack must leave no retrieval instruction, got {held:?}"
    );
}

#[tokio::test]
async fn a_type_cloudformation_does_not_publish_is_still_refused() {
    let router = build_router();
    let case = "a type of the same namespace CloudFormation publishes no schema for";

    let template = json!({
        "Resources": {
            "NotAGuide": {
                "Type": UNPUBLISHED_TYPE,
                "Properties": {"Name": "cfn-guide-unknown-type"},
            },
        },
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", "bedrock-retrieval-instruction-unknown-type"),
            ("TemplateBody", &template),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: an unrecognized resource type is refused at submission, got {status} with \
         {body}"
    );
    assert!(
        body.contains(VALIDATION_ERROR)
            && body.contains(&format!("{UNRECOGNIZED_PREFIX}{UNPUBLISHED_TYPE}]")),
        "case {case:?}: expected the {VALIDATION_ERROR} naming {UNPUBLISHED_TYPE}, got {body}"
    );

    // And nothing was created: no stack, and no instruction in the owning service.
    let held = list_instructions(&router).await;
    assert!(
        held.is_empty(),
        "case {case:?}: a refused template creates no retrieval instruction, got {held:?}"
    );
}
