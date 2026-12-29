// SPDX-License-Identifier: CC0-1.0

//! WHICH templated parameter block a target may carry: the block's own API operation has to
//! be one performed on the very resource the target's own ARN names.
//!
//! `Target` is "the schedule's target. EventBridge Scheduler supports templated target that
//! invoke common API operations, as well as universal targets … You can only specify one
//! templated or universal target for a schedule."
//! (`smithy_query(query="shape", shape="com.amazonaws.scheduler#Target")`). Each templated
//! block the structure declares states, in its own documentation, the ONE API operation it
//! templates, and so the one kind of resource the schedule has to be pointed at for that
//! block to mean anything:
//!
//! | member | the API operation it templates | the target it stands on |
//! |---|---|---|
//! | `EcsParameters` | Amazon ECS `RunTask` | an ECS cluster |
//! | `EventBridgeParameters` | EventBridge `PutEvents` | an event bus of that API |
//! | `EventBridgePutEventsV2Parameters` | EventBridge event bus v2 `PutEvents` | an event bus of the v2 API |
//! | `EventBridgePutRawEventsParameters` | EventBridge event bus v2 `PutRawEvents` | an event bus of the v2 API |
//! | `KinesisParameters` | Amazon Kinesis `PutRecord` | a Kinesis data stream |
//! | `SageMakerPipelineParameters` | Amazon SageMaker `StartPipelineExecution` | a SageMaker pipeline |
//! | `SqsParameters` | Amazon SQS `SendMessage` | an Amazon SQS queue |
//!
//! WHICH of those operations an occurrence makes is decided by `Target$Arn` — the resource
//! the schedule delivers to — so a block whose operation is performed on another resource
//! describes a call this schedule will never make: the parameters would be stored and then
//! ignored for ever. The requirement is therefore about TWO members together (the ARN and
//! the block), which no boundary walk over one member can state, so it is this service's own
//! check, made when the schedule is WRITTEN and before anything is persisted
//! ([`target_parameters_violation`]).
//!
//! A block is admitted where the target named is the resource its own API operation is
//! performed on. The two blocks of the event bus V2 API —
//! `EventBridgePutEventsV2Parameters` and `EventBridgePutRawEventsParameters` — template that
//! API's `PutEvents` and `PutRawEvents`, which publish onto a bus of the V2 API
//! (`event-busv2/<name>/<id>`), and so stand on a bus of THAT API and on no other: the
//! `PutEvents` of the API modelled before it is another operation on another resource, which
//! is what `EventBridgeParameters` templates.
//!
//! Which resource an ARN names is read through the one caller-supplied-ARN parse this tree
//! keeps (`::service_common::arn::parse`) and answered by the very predicate the DISPATCH
//! half invokes that kind of target through ([`super::ecs_run_task::names_cluster`],
//! [`super::event_bridge_target::names_event_bus`],
//! [`super::event_bridge_target::names_event_bus_v2`],
//! [`super::kinesis_stream::names_stream`], [`super::sagemaker_pipeline::names_pipeline`]),
//! so a block's target cannot drift from the target an occurrence of that block calls on.
//! The ARN's FORM is already settled by then ([`super::target_arn`]), so a value that is no
//! ARN never reaches this rule. A UNIVERSAL target's ARN names this service and an API
//! operation of its own (`arn:aws:scheduler:::aws-sdk:<service>:<operation>`,
//! [`super::universal_target`]), so it names no resource a templated block's operation is
//! performed on and carries none: a universal target is the alternative to a templated one,
//! not a target that takes templated parameters.
//!
//! One concern, shared by the two operations that WRITE a schedule: both carry `Target`, so
//! an update cannot move a stored schedule onto a parameter block a create would have
//! refused.
//!
//! The refusal is the 400 `ValidationException` the whole write surface takes for a request
//! it will not store, and its sentence names the block that does not belong — the one thing
//! a caller needs in order to correct the request ([`parameters_not_supported`]).

use crate::ops::types::Target;

use super::ecs_run_task::names_cluster;
use super::event_bridge_target::{names_event_bus, names_event_bus_v2};
use super::invocation::SQS_ARN_NAMESPACE;
use super::kinesis_stream::names_stream;
use super::sagemaker_pipeline::names_pipeline;

/// How this service states a templated parameter block carried by a target whose ARN names
/// another service's resource: it names the block, and nothing of the block's contents —
/// the objection is to the block being there at all.
///
/// `member` is the block as the API spells it (`Target`'s own member name), which is how a
/// caller wrote it in the request.
fn parameters_not_supported(member: &str) -> String {
    format!("Parameters {member} not supported for the target.")
}

/// The target a templated parameter block stands on: whether an ARN names the resource that
/// block's own API operation is performed on.
///
/// One per block, read from the very predicate the DISPATCH half invokes that kind of target
/// through ([`super::invocation`]), so the target a block is accepted on and the target an
/// occurrence of it is performed on cannot drift apart.
type StandsOn = fn(&::service_common::arn::Arn<'_>) -> bool;

/// Whether `parsed` names an Amazon SQS QUEUE, which is the resource `SendMessage` is
/// performed on.
///
/// That service's ARNs carry the queue's name as their whole resource field and name no
/// other kind of resource, so the vendor alone says a queue is what the value names.
fn names_queue(parsed: &::service_common::arn::Arn<'_>) -> bool {
    parsed.vendor == SQS_ARN_NAMESPACE
}

/// The templated blocks the request carried, as (the member name the API spells it with, the
/// target the API operation it templates is performed on), in the order `Target` declares
/// them.
///
/// Read off the one `Target` the request built, so a block the caller omitted is not here at
/// all and nothing is said about it.
fn stated_blocks(target: &Target) -> Vec<(&'static str, StandsOn)> {
    [
        (
            target.ecs_parameters.is_some(),
            ("EcsParameters", names_cluster as StandsOn),
        ),
        (
            target.event_bridge_parameters.is_some(),
            ("EventBridgeParameters", names_event_bus as StandsOn),
        ),
        (
            target.event_bridge_put_events_v2_parameters.is_some(),
            (
                "EventBridgePutEventsV2Parameters",
                names_event_bus_v2 as StandsOn,
            ),
        ),
        (
            target.event_bridge_put_raw_events_parameters.is_some(),
            (
                "EventBridgePutRawEventsParameters",
                names_event_bus_v2 as StandsOn,
            ),
        ),
        (
            target.kinesis_parameters.is_some(),
            ("KinesisParameters", names_stream as StandsOn),
        ),
        (
            target.sage_maker_pipeline_parameters.is_some(),
            ("SageMakerPipelineParameters", names_pipeline as StandsOn),
        ),
        (
            target.sqs_parameters.is_some(),
            ("SqsParameters", names_queue as StandsOn),
        ),
    ]
    .into_iter()
    .filter_map(|(stated, block)| stated.then_some(block))
    .collect()
}

/// Refuse a target carrying a templated parameter block whose API operation is not performed
/// on the resource its ARN names; `None` for a target whose blocks all template a call on
/// the resource it points at, and for one carrying no templated block at all.
///
/// The first such block in the order `Target` declares its members is the one reported: a
/// refusal states one objection, and the declaration order is the only order the request
/// itself can be read in.
///
/// A target whose `Arn` is no ARN names no resource here and is left to the ARN-form rule
/// ([`super::target_arn::target_arn_violation`]), which both writing operations apply first.
pub(crate) fn target_parameters_violation(target: &Target) -> Option<String> {
    let parsed = ::service_common::arn::parse(&target.arn)?;
    stated_blocks(target)
        .into_iter()
        .find(|(_, stands_on)| !stands_on(&parsed))
        .map(|(member, _)| parameters_not_supported(member))
}

#[cfg(test)]
mod tests {
    //! The rule this module owns, over every templated block of this model rather than the
    //! one a report cited. The same rule is driven through real requests, on both
    //! operations that write a schedule, in `tests/all/templated_target_parameters.rs`.

    use super::*;
    use crate::ops::types::{
        EcsParameters, EventBridgeParameters, EventBridgePutEventsV2Parameters,
        EventBridgePutRawEventsParameters, KinesisParameters, SageMakerPipelineParameters,
        SqsParameters,
    };

    /// A target naming `arn`, with no templated block.
    fn target(arn: &str) -> Target {
        Target {
            arn: arn.to_string(),
            role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
            ..Target::default()
        }
    }

    /// An event bus of the v1 API, whose `PutEvents` `EventBridgeParameters` templates.
    const V1_BUS: &str = "arn:aws:events:eu-west-2:000000000000:event-bus/orders";

    /// An event bus of the event bus V2 API, in the form that API's own `EventBusArn`
    /// pattern pins (`event-busv2/<name>/[a-z0-9]{25}`).
    const V2_BUS: &str =
        "arn:aws:events:eu-west-2:000000000000:event-busv2/orders/abcdefghijklmnopqrstuvwxy";

    /// A CLUSTER, the resource `RunTask` places a task in.
    const CLUSTER: &str = "arn:aws:ecs:eu-west-2:000000000000:cluster/nightly";

    /// A data STREAM, the resource `PutRecord` writes to.
    const STREAM: &str = "arn:aws:kinesis:eu-west-2:000000000000:stream/s";

    /// A PIPELINE, the resource `StartPipelineExecution` runs.
    const PIPELINE: &str = "arn:aws:sagemaker:eu-west-2:000000000000:pipeline/p";

    /// A FIFO queue, the resource `SendMessage` sends to.
    const QUEUE: &str = "arn:aws:sqs:eu-west-2:000000000000:q.fifo";

    /// A UNIVERSAL target, which names this service and an API operation of its own rather
    /// than a resource.
    const UNIVERSAL: &str = "arn:aws:scheduler:::aws-sdk:sqs:sendMessage";

    /// Each templated block of this model, applied to a target: the member name the API
    /// spells it with, an ARN of the target that block templates a call on, and how the
    /// block is put on a target.
    #[allow(clippy::type_complexity)]
    fn blocks() -> Vec<(&'static str, &'static str, fn(&mut Target))> {
        vec![
            (
                "EcsParameters",
                CLUSTER,
                (|target: &mut Target| {
                    target.ecs_parameters = Some(EcsParameters {
                        task_definition_arn: "arn:aws:ecs:eu-west-2:000000000000:task-definition/t:1"
                            .to_string(),
                        ..EcsParameters::default()
                    });
                }) as fn(&mut Target),
            ),
            (
                "EventBridgeParameters",
                V1_BUS,
                |target: &mut Target| {
                    target.event_bridge_parameters = Some(EventBridgeParameters {
                        detail_type: "Roll-Up".to_string(),
                        source: "orders.nightly".to_string(),
                    });
                },
            ),
            (
                "EventBridgePutEventsV2Parameters",
                V2_BUS,
                |target: &mut Target| {
                    target.event_bridge_put_events_v2_parameters =
                        Some(EventBridgePutEventsV2Parameters {
                            detail_type: "Roll-Up".to_string(),
                            source: "orders.nightly".to_string(),
                        });
                },
            ),
            (
                "EventBridgePutRawEventsParameters",
                V2_BUS,
                |target: &mut Target| {
                    target.event_bridge_put_raw_events_parameters =
                        Some(EventBridgePutRawEventsParameters { metadata: None });
                },
            ),
            (
                "KinesisParameters",
                STREAM,
                |target: &mut Target| {
                    target.kinesis_parameters = Some(KinesisParameters {
                        partition_key: "pk".to_string(),
                    });
                },
            ),
            (
                "SageMakerPipelineParameters",
                PIPELINE,
                |target: &mut Target| {
                    target.sage_maker_pipeline_parameters = Some(SageMakerPipelineParameters {
                        pipeline_parameter_list: None,
                    });
                },
            ),
            (
                "SqsParameters",
                QUEUE,
                |target: &mut Target| {
                    target.sqs_parameters = Some(SqsParameters {
                        message_group_id: Some("orders".to_string()),
                    });
                },
            ),
        ]
    }

    /// Every target ARN the table names, plus the kinds no templated block stands on at all:
    /// a UNIVERSAL target, and the other resources the SAME services name — a rule of the
    /// EventBridge namespace and an ECS task definition — which no templated block's own API
    /// operation is performed on.
    fn every_target() -> Vec<&'static str> {
        blocks()
            .into_iter()
            .map(|(_, arn, _)| arn)
            .chain([
                UNIVERSAL,
                "arn:aws:events:eu-west-2:000000000000:rule/orders/nightly",
                "arn:aws:ecs:eu-west-2:000000000000:task-definition/roll-up:1",
            ])
            .collect()
    }

    /// Every templated block stands on the resource its own API operation is performed on,
    /// and on no other — not on another resource of the same service, and not on a UNIVERSAL
    /// target, which names this service and takes no templated parameters.
    #[test]
    fn a_block_stands_only_on_the_resource_its_api_operation_is_performed_on() {
        for (member, own_arn, apply) in blocks() {
            let mut admitted = target(own_arn);
            apply(&mut admitted);
            let refusal = target_parameters_violation(&admitted);
            assert!(
                refusal.is_none(),
                "case {member:?} on {own_arn:?}: expected it admitted, got {refusal:?}"
            );

            for other in every_target().into_iter().filter(|arn| *arn != own_arn) {
                let mut refused = target(other);
                apply(&mut refused);
                let refusal = target_parameters_violation(&refused);
                assert_eq!(
                    refusal.as_deref(),
                    Some(parameters_not_supported(member).as_str()),
                    "case {member:?} on {other:?}: expected the block refused, got {refusal:?}"
                );
            }
        }
    }

    /// Each block of the event bus V2 API stands on a bus of THAT API — the resource its own
    /// `PutEvents` / `PutRawEvents` publishes onto — and on no other bus: a bus of the API
    /// modelled before it is another resource, whose own `PutEvents` is what
    /// `EventBridgeParameters` templates.
    ///
    /// The rows differ along which bus of the namespace the target names, along the other
    /// resource kinds that namespace names, and along a target of another service; the
    /// columns along which of the two v2 blocks the target states.
    #[test]
    fn a_v2_block_stands_on_a_bus_of_the_v2_api_alone() {
        // (case, the target's ARN, whether a v2 block stands on it)
        let rows: [(&str, &str, bool); 5] = [
            ("a bus of the v2 API", V2_BUS, true),
            ("a bus of the API modelled before it", V1_BUS, false),
            (
                "a rule of the same namespace",
                "arn:aws:events:eu-west-2:000000000000:rule/orders/nightly",
                false,
            ),
            ("a queue", "arn:aws:sqs:eu-west-2:000000000000:q", false),
            ("a universal target", UNIVERSAL, false),
        ];
        // (the member the target states the block at, how the block is put on a target)
        #[allow(clippy::type_complexity)]
        let v2_blocks: [(&str, fn(&mut Target)); 2] = [
            ("EventBridgePutEventsV2Parameters", |target: &mut Target| {
                target.event_bridge_put_events_v2_parameters =
                    Some(EventBridgePutEventsV2Parameters {
                        detail_type: "Roll-Up".to_string(),
                        source: "orders.nightly".to_string(),
                    });
            }),
            ("EventBridgePutRawEventsParameters", |target: &mut Target| {
                target.event_bridge_put_raw_events_parameters =
                    Some(EventBridgePutRawEventsParameters { metadata: None });
            }),
        ];

        for (member, apply) in v2_blocks {
            for (case, arn, stands) in rows {
                let mut stated = target(arn);
                apply(&mut stated);
                let refusal = target_parameters_violation(&stated);
                assert_eq!(
                    refusal.is_none(),
                    stands,
                    "case {member:?} on {case:?} ({arn}): expected it {}, got {refusal:?}",
                    if stands { "admitted" } else { "refused" }
                );
                if !stands {
                    assert_eq!(
                        refusal.as_deref(),
                        Some(parameters_not_supported(member).as_str()),
                        "case {member:?} on {case:?}: expected the block named in the \
                         refusal, got {refusal:?}"
                    );
                }
            }
        }
    }

    /// A target carrying no templated block at all is subject to nothing here, whatever it
    /// names, and the members every target kind may carry are not templated blocks.
    #[test]
    fn a_target_with_no_templated_block_is_admitted() {
        let rows: [(&str, &str); 4] = [
            ("a queue", "arn:aws:sqs:eu-west-2:000000000000:q"),
            (
                "a function",
                "arn:aws:lambda:eu-west-2:000000000000:function:fn",
            ),
            (
                "a state machine",
                "arn:aws:states:eu-west-2:000000000000:stateMachine:sm",
            ),
            (
                "a universal target",
                "arn:aws:scheduler:::aws-sdk:sqs:sendMessage",
            ),
        ];
        for (case, arn) in rows {
            let mut bare = target(arn);
            bare.input = Some("{}".to_string());
            let refusal = target_parameters_violation(&bare);
            assert!(
                refusal.is_none(),
                "case {case:?}: expected it admitted, got {refusal:?}"
            );
        }
    }
}
