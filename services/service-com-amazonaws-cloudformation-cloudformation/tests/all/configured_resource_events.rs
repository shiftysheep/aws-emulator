// SPDX-License-Identifier: CC0-1.0

//! The records a resource's provisioning makes about its CONFIGURATION, end to end over the
//! awsQuery wire.
//!
//! RULE: a resource's provisioning reports no stage of its own between the record that says the
//! work was INITIATED in the service that owns it and the record that ends the transition, for
//! every resource type — including a type that service does not hold usable the instant it
//! accepts the create. So no record of a provisioning carries `StackEvent$DetailedStatus`, and
//! a client that keys on a detailed status reads one only off an event that reports a
//! deployment CloudFormation's own pre-deployment validation refused.
//!
//! `event_detailed_status.rs` owns the POSITIVE half of that — which events carry
//! `VALIDATION_FAILED` — over the stages a create can fail at, and defers to this suite for the
//! resource types it does not deploy: the row below drives the one whose provisioning would
//! report a consistency stage if any type's did (an Amazon SQS queue, the service that
//! documents a created queue as not usable the instant `CreateQueue` answers), beside types
//! whose owning service holds the resource usable at once and a type no owning service holds at
//! all. `resource_progress_event_sequence.rs` owns the records themselves.
//!
//! Every wait here is on the CONDITION the case needs — a stack status that is no longer an
//! operation in flight ([`crate::harness::settled_stack_status`]) — and nothing asserts on
//! elapsed time.

use std::sync::Arc;

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// A router carrying CloudFormation beside the services that own the types the template below
/// declares, all on ONE engine — the shape `core/router/src/lib.rs` mounts every service in.
/// Its own router rather than the shared harness's, which does not mount Amazon SQS.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        engine,
    ));
    router
}

/// The stack the row deploys.
const STACK: &str = "configured-resource-events";

/// Four resources over three owning services, plus a type no owning service holds: the queue is
/// the type whose provisioning would carry a configuration record if any type's did.
const TEMPLATE: &str = r#"{"Resources":{
    "Queue":{"Type":"AWS::SQS::Queue","Properties":{"QueueName":"configured-events-queue"}},
    "Topic":{"Type":"AWS::SNS::Topic","Properties":{"TopicName":"configured-events-topic"}},
    "Param":{"Type":"AWS::SSM::Parameter",
      "Properties":{"Name":"/configured-events/param","Type":"String","Value":"v1"}},
    "Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// Every `(LogicalResourceId, DetailedStatus)` one reader reports a detailed status on, sorted:
/// what the rule is about is WHICH events carry one.
async fn carried_by(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, action, &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected {action} to answer 200, got {code} {body}"
    );
    let mut reported: Vec<(String, String)> = xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| {
            let detailed = xml_text(event, "DetailedStatus")?;
            Some((
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                detailed,
            ))
        })
        .collect();
    reported.sort();
    reported
}

/// A deployment every owning service accepted reports no stage of any resource's provisioning:
/// neither reader of the log carries a detailed status on any of its events.
#[tokio::test]
async fn an_accepted_create_reports_no_configuration_stage() {
    let case = "a queue, a topic, a parameter and a type no service holds";
    let router = router();
    let (code, body) = create_stack(&router, STACK, TEMPLATE, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, STACK).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to be created, got {settled:?}"
    );

    for action in ["DescribeStackEvents", "DescribeEvents"] {
        let carrying = carried_by(&router, case, action, STACK).await;
        assert!(
            carrying.is_empty(),
            "case {case:?}: expected {action} to report no event carrying a DetailedStatus, got \
             {carrying:?}"
        );
    }
}
