// SPDX-License-Identifier: CC0-1.0

//! The identifiers an `AWS::Lambda::EventSourceMapping` PUBLISHES, read back off the deployed
//! stack and compared with what AWS Lambda itself reports for the mapping.
//!
//! RULE under test: **a resource's ARN attribute — the `<Type>Arn` its own return values name
//! and the uniform `Arn`/`ARN` spellings of it — is the ARN the OWNING service minted for that
//! resource, never one CloudFormation composed from the stack and the logical id. For an event
//! source mapping that ARN is the one `GetEventSourceMapping` reports, which AWS Lambda builds
//! around the UUID it assigned (`arn:<partition>:lambda:<region>:<account>:event-source-mapping:
//! <uuid>`, the form `EventSourceMappingArn`'s own pattern spells), so `Fn::GetAtt` over the
//! attribute answers exactly that value.**
//!
//! Why it matters: a template that passes the attribute into an IAM policy, a tag or another
//! service's configuration writes an ARN that must name the mapping. A value composed from the
//! logical id names nothing, so every grant and lookup built on it silently fails while the
//! stack reports success.
//!
//! The one stack declares TWO mappings over two queues, so a value composed per logical id
//! would differ from the mapping's own for each of them independently, and publishes BOTH
//! spellings of the attribute for each — the type's own `EventSourceMappingArn` and the uniform
//! `Arn` — because one resource has one ARN whatever the name reading it is spelled like.
//!
//! Every expected value is the one AWS Lambda reported or the stack published; nothing here
//! composes an ARN of its own.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::failure_reasons;
use crate::harness::settled_stack_status;
use crate::stack_lifecycle::{acknowledging_iam, call, create_stack, member, xml_text, REGION};

/// The `StackStatus` the stack has to settle on before anything is read.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// Where one mapping is addressed inside (`GET /2015-03-31/event-source-mappings/{UUID}`).
const MAPPINGS_URI: &str = "/2015-03-31/event-source-mappings";

/// The member every call about a mapping answers its own ARN under.
const MAPPING_ARN_MEMBER: &str = "EventSourceMappingArn";

/// The segment an event source mapping's ARN names the resource with, and the SEPARATOR
/// `EventSourceMappingArn`'s pattern puts between it and the UUID — a colon, not a slash.
const MAPPING_ARN_SEGMENT: &str = ":event-source-mapping:";

/// The logical ids the stack declares: the two queues and the mappings over them.
const MAPPINGS: &[(&str, &str, u64)] = &[
    ("FirstTrigger", "FirstQueue", 1),
    ("SecondTrigger", "SecondQueue", 5),
];

/// The stack every case of this suite deploys.
const STACK: &str = "esm-published-arn";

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

/// One AWS Lambda read through the same router over its restJson1 wire.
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

/// The template the stack deploys: the two queues, the role the pollers act as, the function
/// they invoke and one mapping per queue — each publishing both spellings of its ARN.
fn template() -> String {
    let mut resources = json!({
        "ConsumerRole": {
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "lambda.amazonaws.com" },
                        "Action": "sts:AssumeRole",
                    }],
                },
                "Policies": [{
                    "PolicyName": "consume",
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        // The queues belong to this same stack, so the grant names the ACTIONS
                        // the poller makes rather than resources the role would have to follow.
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": [
                                "sqs:ReceiveMessage",
                                "sqs:DeleteMessage",
                                "sqs:GetQueueAttributes",
                            ],
                            "Resource": "*",
                        }],
                    },
                }],
            },
        },
        "Consumer": {
            "Type": "AWS::Lambda::Function",
            "Properties": {
                "FunctionName": "esm-published-arn-consumer",
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Role": { "Fn::GetAtt": ["ConsumerRole", "Arn"] },
                "Code": { "ZipFile": "def handler(event, context):\n    return {}\n" },
            },
        },
    });
    let mut outputs = json!({});
    let declared = resources
        .as_object_mut()
        .expect("the declared resources are an object");
    let published = outputs
        .as_object_mut()
        .expect("the declared outputs are an object");
    for (mapping, queue, batch) in MAPPINGS {
        declared.insert(
            (*queue).to_string(),
            json!({
                "Type": "AWS::SQS::Queue",
                "Properties": { "QueueName": format!("{STACK}-{}", queue.to_lowercase()) },
            }),
        );
        declared.insert(
            (*mapping).to_string(),
            json!({
                "Type": "AWS::Lambda::EventSourceMapping",
                "Properties": {
                    "FunctionName": { "Ref": "Consumer" },
                    "EventSourceArn": { "Fn::GetAtt": [queue, "Arn"] },
                    "BatchSize": batch,
                    "Enabled": true,
                },
            }),
        );
        // Both spellings of the attribute, so the stack publishes what each name resolves to.
        for attribute in ["Arn", MAPPING_ARN_MEMBER] {
            published.insert(
                format!("{mapping}{attribute}"),
                json!({ "Value": { "Fn::GetAtt": [mapping, attribute] } }),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "event source mappings publishing the ARNs AWS Lambda minted",
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// The physical id the stack published for one of its logical resources — for a mapping, "Ref
/// returns the event source mapping's ID", the id AWS Lambda assigned it.
async fn physical_id(router: &MultiServiceRouter, case: &str, logical: &str) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", STACK),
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

#[tokio::test]
async fn a_mappings_published_arn_is_the_one_lambda_minted_for_it() {
    let case = "two mappings over two queues of one stack";
    let router = deployed_router();
    let (code, body) = create_stack(&router, STACK, &template(), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    let status = settled_stack_status(case, &router, REGION, STACK).await;
    if status != CREATE_COMPLETE {
        let reasons = failure_reasons(&router, STACK).await;
        panic!("case {case:?}: expected the stack to deploy, got {status} with {reasons:?}");
    }
    let (code, deployed) = call(&router, "DescribeStacks", &[member("StackName", STACK)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStacks to answer, got {code} {deployed}"
    );

    for (mapping, _, _) in MAPPINGS {
        let case = format!("{case}: {mapping}");
        let case = case.as_str();
        let uuid = physical_id(&router, case, mapping).await;

        // What AWS Lambda reports for the mapping the stack created — the authority on its ARN.
        let (code, held) = lambda(&router, &format!("{MAPPINGS_URI}/{uuid}")).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Lambda to hold the mapping {uuid:?}, got {code} {held}"
        );
        let minted = held[MAPPING_ARN_MEMBER].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected Lambda to report the mapping's ARN, got {held}")
        });

        // Each spelling of the attribute answers exactly that ARN.
        for attribute in ["Arn", MAPPING_ARN_MEMBER] {
            let key = format!("{mapping}{attribute}");
            let published = crate::stack_lifecycle::output_value(&deployed, &key)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the stack to publish {key:?}, got {deployed}")
                });
            assert_eq!(
                published, minted,
                "case {case:?} attribute {attribute:?}: expected the ARN Lambda minted \
                 {minted:?}, got {published:?}"
            );
        }

        // ...and that ARN names the mapping by the UUID AWS Lambda assigned, after the fixed
        // segment and the separator the member's own pattern spells.
        assert!(
            minted.ends_with(&format!("{MAPPING_ARN_SEGMENT}{uuid}")),
            "case {case:?}: expected the ARN to end with {MAPPING_ARN_SEGMENT}{uuid}, got \
             {minted:?}"
        );
        assert!(
            !minted.contains("event-source-mapping/"),
            "case {case:?}: expected the colon separator the pattern spells, got {minted:?}"
        );
        assert!(
            !minted.contains(mapping),
            "case {case:?}: expected an ARN built from the mapping's own id rather than from the \
             logical id {mapping:?}, got {minted:?}"
        );
    }
}
