// SPDX-License-Identifier: CC0-1.0

//! What the AWS SAM transform makes of the ASYNCHRONOUS-INVOCATION targets a serverless
//! function declares, read back off the DEPLOYED stack.
//!
//! RULE under test: **a `AWS::Serverless::Function` that names an asynchronous-invocation
//! target — the `DeadLetterQueue` a failed event's payload is parked in, or an
//! `EventInvokeConfig` destination an invocation record is delivered to — expands into the
//! Lambda configuration that names it (a `DeadLetterConfig` on the function, and an
//! `AWS::Lambda::EventInvokeConfig` of its own under `<Function>EventInvokeConfig`) AND, on the
//! execution role the transform generates for that function, an inline policy allowing the
//! write the target's own service takes — because AWS Lambda delivers to such a target ACTING
//! AS the function's execution role and refuses the configuration outright when the policies in
//! force on that role withhold the write.** So the stack reaches `CREATE_COMPLETE` and the
//! configuration is really in force in AWS Lambda, rather than the deploy failing on a grant SAM
//! was supposed to have made or completing with the routing silently dropped.
//!
//! The rows differ along what the rule generalises over: WHICH property names the target (the
//! dead-letter one, an `EventInvokeConfig` destination, both at once), the KIND of target (a
//! queue, a topic) and so the write it takes, and how the target is spelled (a reference to a
//! resource of the same template, a literal ARN).
//!
//! Every observation is one a client makes: the stack's status and its processed template over
//! the awsQuery wire, and the function's configuration and its asynchronous-invocation
//! configuration over AWS Lambda's own restJson1 wire — so what is asserted is that the
//! configuration is HELD, not merely written into a template. Every expected value is computed
//! from what the row declared, except the identifiers the owning services mint.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::failure_reasons;
use crate::harness::settled_stack_status;
use crate::iam_identity_resources::xml_policy_document;
use crate::stack_lifecycle::{
    call, create_stack, get_template, iam, member, xml_text, xml_unescape, REGION,
};

/// The macro the AWS Serverless Application Model is published as.
const TRANSFORM: &str = "AWS::Serverless-2016-10-31";

/// The `StackStatus` every row's stack has to settle on: the grant the transform makes is what
/// lets AWS Lambda accept the configuration, so a row that rolls back is the defect.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The resource type an `EventInvokeConfig` expands into, and the suffix its logical id carries
/// after the function's own.
const EVENT_INVOKE_CONFIG_TYPE: &str = "AWS::Lambda::EventInvokeConfig";
const EVENT_INVOKE_CONFIG_SUFFIX: &str = "EventInvokeConfig";

/// The logical ids every row's template uses: the function, the queue declared beside it and
/// the role the transform generates (`<Function>Role`).
const FUNCTION: &str = "Fn";
const QUEUE: &str = "Dlq";

/// A topic no template declares, named by a literal ARN: a dead-letter target may be "an Amazon
/// SQS queue or Amazon SNS topic", and a declaration is free to name one that lives outside the
/// stack.
const EXTERNAL_TOPIC: &str = "arn:aws:sns:us-east-1:000000000000:sam-async-failures";

/// A router carrying CloudFormation and the services this estate lives in, all on ONE engine —
/// the shape `core/router/src/lib.rs` mounts every service in.
///
/// Its own router rather than the shared harness's, for the reason
/// `declared_topic_policy_decides_the_alarm_action.rs` records: mounting Amazon SQS for every
/// suite of this target would change what the accounts those suites build hold.
fn deployed_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One AWS Lambda read through the same router over its restJson1 wire: the status and the
/// parsed answer.
async fn lambda(router: &MultiServiceRouter, path: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://lambda.{REGION}.amazonaws.com{path}"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body().to_vec();
    let answered: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
    };
    (status, answered)
}

/// Which target a row names, and so what the generated role must be allowed to do with it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The queue the same template declares, named through `Fn::GetAtt`.
    Queue,
    /// A topic outside the stack, named by its ARN.
    Topic,
}

impl Target {
    /// The target as the declaration spells it.
    fn declared(self) -> Value {
        match self {
            Self::Queue => json!({ "Fn::GetAtt": [QUEUE, "Arn"] }),
            Self::Topic => json!(EXTERNAL_TOPIC),
        }
    }

    /// The `Type` the declaration states for it.
    fn kind(self) -> &'static str {
        match self {
            Self::Queue => "SQS",
            Self::Topic => "SNS",
        }
    }

    /// The call Lambda's delivery to such a target makes, which is what the generated grant has
    /// to allow.
    fn action(self) -> &'static str {
        match self {
            Self::Queue => "sqs:SendMessage",
            Self::Topic => "sns:Publish",
        }
    }
}

/// One row of the table: the asynchronous targets a function declares and what the deployed
/// stack must therefore hold.
struct Row {
    case: &'static str,
    stack: &'static str,
    queue: &'static str,
    /// The `DeadLetterQueue` target the declaration names, where it names one.
    dead_letter: Option<Target>,
    /// The `EventInvokeConfig` on-failure destination it names, where it names one.
    on_failure: Option<Target>,
    /// The `MaximumRetryAttempts` the configuration states, which the generated resource has to
    /// carry through.
    retries: Option<i64>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a dead-letter queue declared beside the function",
            stack: "sam-async-dlq-queue",
            queue: "sam-async-dlq-queue-parked",
            dead_letter: Some(Target::Queue),
            on_failure: None,
            retries: None,
        },
        Row {
            case: "a dead-letter topic outside the stack, named by its ARN",
            stack: "sam-async-dlq-topic",
            queue: "sam-async-dlq-topic-unused",
            dead_letter: Some(Target::Topic),
            on_failure: None,
            retries: None,
        },
        Row {
            case: "an on-failure destination routing a failed asynchronous event to the queue",
            stack: "sam-async-on-failure-queue",
            queue: "sam-async-on-failure-queue-records",
            dead_letter: None,
            on_failure: Some(Target::Queue),
            retries: Some(0),
        },
        Row {
            case: "an on-failure topic, so the record's write is a publish",
            stack: "sam-async-on-failure-topic",
            queue: "sam-async-on-failure-topic-unused",
            dead_letter: None,
            on_failure: Some(Target::Topic),
            retries: Some(2),
        },
        Row {
            case: "both at once: the queue parks the payload and the record is published",
            stack: "sam-async-both",
            queue: "sam-async-both-parked",
            dead_letter: Some(Target::Queue),
            on_failure: Some(Target::Topic),
            retries: Some(1),
        },
    ]
}

/// The template one row deploys: the queue it declares and the serverless function whose
/// asynchronous targets the row states.
fn template(row: &Row) -> String {
    let mut properties = json!({
        "Handler": "index.handler",
        "Runtime": "python3.12",
        "InlineCode": "def handler(event, context):\n    raise Exception('no')\n",
    });
    let members = properties
        .as_object_mut()
        .expect("the declaration's properties are an object");
    if let Some(target) = row.dead_letter {
        members.insert(
            "DeadLetterQueue".to_string(),
            json!({ "Type": target.kind(), "TargetArn": target.declared() }),
        );
    }
    if let Some(target) = row.on_failure {
        let mut configuration = json!({
            "DestinationConfig": {
                "OnFailure": { "Type": target.kind(), "Destination": target.declared() },
            },
        });
        if let (Some(retries), Some(stated)) = (row.retries, configuration.as_object_mut()) {
            stated.insert("MaximumRetryAttempts".to_string(), json!(retries));
        }
        members.insert("EventInvokeConfig".to_string(), configuration);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Transform": TRANSFORM,
        "Resources": {
            QUEUE: { "Type": "AWS::SQS::Queue", "Properties": { "QueueName": row.queue } },
            FUNCTION: { "Type": "AWS::Serverless::Function", "Properties": properties },
        },
        "Outputs": {
            "QueueArn": { "Value": { "Fn::GetAtt": [QUEUE, "Arn"] } },
        },
    })
    .to_string()
}

/// The processed template of `stack`, as the document a client parses.
async fn processed_template(router: &MultiServiceRouter, case: &str, stack: &str) -> Value {
    let (code, body) = get_template(router, stack, Some("Processed")).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetTemplate to answer, got {code} {body}"
    );
    let template = xml_text(&body, "TemplateBody")
        .map(|template| xml_unescape(&template))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a processed template body, got {body}")
        });
    serde_json::from_str(&template).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON processed template, got {error} on {template}")
    })
}

/// The physical id the stack published for one of its logical resources.
async fn physical_id(router: &MultiServiceRouter, case: &str, stack: &str, logical: &str) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource({logical:?}) to answer, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_else(|| {
        panic!("case {case:?}: expected a physical id for {logical:?}, got {body}")
    })
}

/// The ARN the stack published for the queue it declared, which is the value a `Fn::GetAtt`
/// over it resolved to — so the target this suite expects is the one the stack itself computed.
async fn published_queue_arn(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStacks to answer, got {code} {body}"
    );
    crate::stack_lifecycle::output_value(&body, "QueueArn").unwrap_or_else(|| {
        panic!("case {case:?}: expected the stack to publish the queue's ARN, got {body}")
    })
}

/// Every `(PolicyName, Action, Resource)` the generated role's inline policies grant, read off
/// the processed template.
fn granted(role: &Value) -> Vec<(String, String, Value)> {
    role.get("Properties")
        .and_then(|properties| properties.get("Policies"))
        .and_then(Value::as_array)
        .map(|policies| {
            policies
                .iter()
                .flat_map(|policy| {
                    let name = policy["PolicyName"].as_str().unwrap_or_default().to_string();
                    policy["PolicyDocument"]["Statement"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(move |statement| {
                            (
                                name.clone(),
                                statement["Action"].as_str().unwrap_or_default().to_string(),
                                statement["Resource"].clone(),
                            )
                        })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn every_declared_async_target_is_granted_and_configured() {
    let router = deployed_router();
    for row in rows() {
        let case = row.case;
        let body = template(&row);
        let (code, answered) = create_stack(
            &router,
            row.stack,
            &body,
            &[
                member("Capabilities.member.1", "CAPABILITY_IAM"),
                member("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} {answered}"
        );
        let status = settled_stack_status(case, &router, REGION, row.stack).await;
        if status != CREATE_COMPLETE {
            let reasons = failure_reasons(&router, row.stack).await;
            panic!(
                "case {case:?}: expected the stack to deploy what the transform generated, got \
                 {status} with {reasons:?}"
            );
        }

        let queue_arn = published_queue_arn(&router, case, row.stack).await;
        let expected_target = |target: Target| match target {
            Target::Queue => queue_arn.clone(),
            Target::Topic => EXTERNAL_TOPIC.to_string(),
        };
        let processed = processed_template(&router, case, row.stack).await;
        let resources = processed
            .get("Resources")
            .cloned()
            .unwrap_or(Value::Null);

        // 1. The generated role is allowed exactly the write each declared target takes, over
        //    the target as the declaration named it — and the role the stack really deployed
        //    holds that grant against the ARN the intrinsic resolved to.
        let role = resources
            .get(format!("{FUNCTION}Role"))
            .cloned()
            .unwrap_or(Value::Null);
        let allowed = granted(&role);
        let deployed_role = physical_id(&router, case, row.stack, &format!("{FUNCTION}Role")).await;
        for target in [row.dead_letter, row.on_failure].into_iter().flatten() {
            let declared = target.declared();
            let policy = allowed
                .iter()
                .find(|(_, action, resource)| {
                    action == target.action() && *resource == declared
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the generated role to allow {:?} on {declared}, \
                         got {allowed:?}",
                        target.action()
                    )
                });
            let (code, body) = iam(
                &router,
                "GetRolePolicy",
                &[("RoleName", &deployed_role), ("PolicyName", &policy.0)],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected GetRolePolicy({deployed_role:?}, {:?}) to answer, got \
                 {code} {body}",
                policy.0
            );
            let held = xml_policy_document(&body, "PolicyDocument").unwrap_or_else(|| {
                panic!("case {case:?}: expected a deployed document for {:?}, got {body}", policy.0)
            });
            let wanted = expected_target(target);
            assert!(
                held.contains(&wanted) && held.contains(target.action()),
                "case {case:?}: expected the deployed grant to allow {:?} on {wanted:?}, got \
                 {held:?}",
                target.action()
            );
        }
        if row.dead_letter.is_none() && row.on_failure.is_none() {
            assert!(
                allowed.is_empty(),
                "case {case:?}: expected no asynchronous grant at all, got {allowed:?}"
            );
        }

        // 2. An `EventInvokeConfig` is a resource of the processed template, named for the
        //    function...
        let configuration_id = format!("{FUNCTION}{EVENT_INVOKE_CONFIG_SUFFIX}");
        let declared_configuration = resources.get(&configuration_id).cloned();
        assert_eq!(
            declared_configuration
                .as_ref()
                .and_then(|resource| resource["Type"].as_str()),
            row.on_failure.map(|_| EVENT_INVOKE_CONFIG_TYPE),
            "case {case:?}: expected {configuration_id:?} to be declared exactly when the \
             function states an EventInvokeConfig, got {resources}"
        );

        let function = physical_id(&router, case, row.stack, FUNCTION).await;

        // 3. ...and the configuration is really HELD by AWS Lambda for the function's
        //    unpublished version, which is what routes a failed asynchronous event.
        let (code, held) = lambda(
            &router,
            &format!("/2019-09-25/functions/{function}/event-invoke-config?Qualifier=%24LATEST"),
        )
        .await;
        match row.on_failure {
            Some(target) => {
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected Lambda to hold the configuration the stack put, got \
                     {code} {held}"
                );
                let wanted = expected_target(target);
                assert_eq!(
                    held["DestinationConfig"]["OnFailure"]["Destination"].as_str(),
                    Some(wanted.as_str()),
                    "case {case:?}: expected the on-failure destination {wanted:?}, got {held}"
                );
                assert_eq!(
                    held["MaximumRetryAttempts"].as_i64(),
                    row.retries,
                    "case {case:?}: expected the declared retry budget {:?}, got {held}",
                    row.retries
                );
            }
            None => assert_eq!(
                code, 404,
                "case {case:?}: expected Lambda to hold no configuration, got {code} {held}"
            ),
        }

        // 4. The dead-letter target the declaration named is the one the function carries.
        let (code, configuration) = lambda(
            &router,
            &format!("/2015-03-31/functions/{function}/configuration"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetFunctionConfiguration to answer, got {code} \
             {configuration}"
        );
        assert_eq!(
            configuration["DeadLetterConfig"]["TargetArn"].as_str(),
            row.dead_letter.map(expected_target).as_deref(),
            "case {case:?}: expected the declared dead-letter target, got {configuration}"
        );
    }
}
