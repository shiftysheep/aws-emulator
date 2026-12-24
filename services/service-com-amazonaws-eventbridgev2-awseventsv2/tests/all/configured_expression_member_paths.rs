// SPDX-License-Identifier: CC0-1.0

//! WHICH member a configured-value refusal names, and the one sentence it names
//! it in.
//!
//! RULE — every scalar member of a target's parameters block documented as
//! accepting "a literal or a JSONata expression" (`SqsParameters`: "All scalar
//! values accept a literal or a JSONata expression (e.g. `{% $events.Data.groupId
//! %}`)", `LambdaParameters`: "Every string member accepts a literal or a JSONata
//! expression", and each such member's own "Accepts JSONata expression" —
//! `smithy_query(query="shape", shape="LambdaParameters,SqsParameters,\
//! SnsParameters,KinesisParameters,StepFunctionsParameters,HttpParameters,\
//! MskParameters")`) is held to ONE reading by the call that writes it: a value
//! whose `{%`/`%}` delimiters enclose the whole of it is an expression and has to
//! be a text the language admits, and one the language does not admit is refused
//! `InvalidInputException` (400, client) with a single sentence whose ONLY
//! variable part is the dotted path of the member at fault — `<Block>.<Member>`,
//! as the request wrote it — and whose remainder is fixed text, the same text
//! wherever the fault is. A value the language DOES admit is stored as the caller
//! wrote it and reported by every later read.
//!
//! WHICH values are read as an expression at all is
//! `crate::configured_value_classification`'s rule, and this suite asserts
//! nothing of its own about that: a value the delimiters enclose only after
//! whitespace is trimmed is read as the expression it encloses there, so such a
//! value appears here only with enclosed text the language does not admit, which
//! is refused for that text.
//!
//! The rows span what the rule generalises over: every parameters block of the
//! model that carries such a member and every one of those members, the target
//! each block goes with, and the form of the value (text the language does not
//! admit in three forms, one of them written with whitespace around the
//! delimiters, and a text it admits) — so a refusal names the request's OWN
//! member rather than the one a report happened to be filed about, and the
//! sentence it is named in is the same sentence everywhere.
//!
//! Nothing here waits on the wall clock: the one wait is for the bus to REPORT
//! `ACTIVE`, polled by the harness under a generous deadline.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::types::{
    DescribeSubscriberInput, HttpParameters, InvokeConfiguration, KinesisParameters,
    LambdaParameters, MskParameters, SnsParameters, SqsParameters, StepFunctionsParameters,
};

use crate::configured_value_classification::not_an_expression;
use crate::modelled_input_refusal::{
    create_subscriber, fresh_client_token, refusal, rendered, Wire, INVALID_INPUT_EXCEPTION, REGION,
};
use crate::webhook_event_source::ACCOUNT;

/// Values whose delimiters enclose the WHOLE value and whose enclosed text the
/// language does not admit, cycled across the rows: a path that ends at a
/// separator, an operator with no right operand, an unclosed bracket, and the
/// first of those written with whitespace around its delimiters.
const NOT_ADMITTED: [&str; 4] = [
    "{% $events.Data. %}",
    "{% 1 + %}",
    "{% $events[ %}",
    "  {% $events.Data. %}  ",
];

/// A value the delimiters enclose that the language DOES admit, which every row
/// is also created with: the create is served and the value is read back as the
/// caller wrote it.
const ADMITTED: &str = "{% $events.Data.detail.value %}";

/// The Kafka topic an MSK row that is not about `TopicName` produces to: a
/// literal, so the member the row IS about is the only expression in the block.
const TOPIC: &str = "orders";

/// How an MSK target is reached, a required member of its block
/// (`MskParameters$Connectivity`).
const CONNECTIVITY: &str = "PUBLIC";

/// The target a parameters block goes with, as `InvokeConfiguration$TargetArn`
/// names it: the block a subscriber may state follows from the service its target
/// ARN names, so each row is created on the target its own block belongs to.
#[derive(Clone, Copy)]
enum Target {
    /// An AWS Lambda function, the target `LambdaParameters` goes with.
    Function,
    /// An Amazon SQS queue.
    Queue,
    /// An Amazon SNS topic.
    Topic,
    /// An Amazon Kinesis data stream.
    Stream,
    /// An Amazon MSK cluster.
    Cluster,
    /// An AWS Step Functions state machine.
    StateMachine,
    /// An Amazon API Gateway stage, one of the two HTTP endpoint forms.
    HttpEndpoint,
}

impl Target {
    /// This target's ARN, in the calling account and region.
    fn arn(self) -> String {
        match self {
            Self::Function => format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:configured"),
            Self::Queue => format!("arn:aws:sqs:{REGION}:{ACCOUNT}:configured"),
            Self::Topic => format!("arn:aws:sns:{REGION}:{ACCOUNT}:configured"),
            Self::Stream => format!("arn:aws:kinesis:{REGION}:{ACCOUNT}:stream/configured"),
            Self::Cluster => format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/configured/\
                 11111111-2222-3333-4444-555555555555-7"
            ),
            Self::StateMachine => {
                format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:configured")
            }
            Self::HttpEndpoint => {
                format!("arn:aws:execute-api:{REGION}:{ACCOUNT}:abcdef1234/prod/POST/orders")
            }
        }
    }
}

/// One member the rule covers: the path a refusal names it by, the target whose
/// block carries it, how a value is written into that block, and how a later read
/// reports it back.
struct Member {
    /// The dotted path of the member, as the model names both of its parts.
    path: &'static str,
    /// The target the member's own block goes with.
    target: Target,
    /// Write `value` into this member, replacing the block it sits in.
    write: fn(&mut InvokeConfiguration, &str),
    /// This member's value, off a configuration a read reported.
    read: fn(&InvokeConfiguration) -> Option<String>,
}

/// Every member of the model that carries a literal or an expression, block by
/// block, named as the model names it.
///
/// `UniversalTargetParameters$InvocationTimeoutSeconds` is not one: it is
/// documented as "Must be a literal integer; JSONata expressions are not
/// supported for this field", so what that member accepts is its own question
/// rather than this rule's.
fn members() -> Vec<Member> {
    vec![
        Member {
            path: "LambdaParameters.Qualifier",
            target: Target::Function,
            write: |configuration, value| {
                configuration.lambda_parameters = Some(LambdaParameters {
                    qualifier: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .lambda_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.qualifier.clone())
            },
        },
        Member {
            path: "LambdaParameters.DurableExecutionName",
            target: Target::Function,
            write: |configuration, value| {
                configuration.lambda_parameters = Some(LambdaParameters {
                    durable_execution_name: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .lambda_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.durable_execution_name.clone())
            },
        },
        Member {
            path: "LambdaParameters.TenantId",
            target: Target::Function,
            write: |configuration, value| {
                configuration.lambda_parameters = Some(LambdaParameters {
                    tenant_id: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .lambda_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.tenant_id.clone())
            },
        },
        Member {
            path: "LambdaParameters.InvocationTimeoutSeconds",
            target: Target::Function,
            write: |configuration, value| {
                configuration.lambda_parameters = Some(LambdaParameters {
                    invocation_timeout_seconds: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .lambda_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.invocation_timeout_seconds.clone())
            },
        },
        Member {
            path: "SqsParameters.MessageGroupId",
            target: Target::Queue,
            write: |configuration, value| {
                configuration.sqs_parameters = Some(SqsParameters {
                    message_group_id: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sqs_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.message_group_id.clone())
            },
        },
        Member {
            path: "SqsParameters.MessageDeduplicationId",
            target: Target::Queue,
            write: |configuration, value| {
                configuration.sqs_parameters = Some(SqsParameters {
                    message_deduplication_id: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sqs_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.message_deduplication_id.clone())
            },
        },
        Member {
            path: "SqsParameters.DelaySeconds",
            target: Target::Queue,
            write: |configuration, value| {
                configuration.sqs_parameters = Some(SqsParameters {
                    delay_seconds: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sqs_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.delay_seconds.clone())
            },
        },
        Member {
            path: "SnsParameters.MessageGroupId",
            target: Target::Topic,
            write: |configuration, value| {
                configuration.sns_parameters = Some(SnsParameters {
                    message_group_id: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sns_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.message_group_id.clone())
            },
        },
        Member {
            path: "SnsParameters.MessageDeduplicationId",
            target: Target::Topic,
            write: |configuration, value| {
                configuration.sns_parameters = Some(SnsParameters {
                    message_deduplication_id: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sns_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.message_deduplication_id.clone())
            },
        },
        Member {
            path: "SnsParameters.Subject",
            target: Target::Topic,
            write: |configuration, value| {
                configuration.sns_parameters = Some(SnsParameters {
                    subject: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sns_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.subject.clone())
            },
        },
        Member {
            path: "SnsParameters.MessageStructure",
            target: Target::Topic,
            write: |configuration, value| {
                configuration.sns_parameters = Some(SnsParameters {
                    message_structure: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .sns_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.message_structure.clone())
            },
        },
        Member {
            path: "KinesisParameters.PartitionKey",
            target: Target::Stream,
            write: |configuration, value| {
                configuration.kinesis_parameters = Some(KinesisParameters {
                    partition_key: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .kinesis_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.partition_key.clone())
            },
        },
        Member {
            path: "KinesisParameters.ExplicitHashKey",
            target: Target::Stream,
            write: |configuration, value| {
                configuration.kinesis_parameters = Some(KinesisParameters {
                    explicit_hash_key: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .kinesis_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.explicit_hash_key.clone())
            },
        },
        Member {
            path: "MskParameters.TopicName",
            target: Target::Cluster,
            write: |configuration, value| {
                configuration.msk_parameters = Some(MskParameters {
                    topic_name: value.to_string(),
                    connectivity: CONNECTIVITY.to_string(),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .msk_parameters
                    .as_ref()
                    .map(|parameters| parameters.topic_name.clone())
            },
        },
        Member {
            path: "MskParameters.PartitionKey",
            target: Target::Cluster,
            write: |configuration, value| {
                configuration.msk_parameters = Some(MskParameters {
                    topic_name: TOPIC.to_string(),
                    partition_key: Some(value.to_string()),
                    connectivity: CONNECTIVITY.to_string(),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .msk_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.partition_key.clone())
            },
        },
        Member {
            path: "StepFunctionsParameters.Name",
            target: Target::StateMachine,
            write: |configuration, value| {
                configuration.step_functions_parameters = Some(StepFunctionsParameters {
                    name: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .step_functions_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.name.clone())
            },
        },
        Member {
            path: "StepFunctionsParameters.TraceHeader",
            target: Target::StateMachine,
            write: |configuration, value| {
                configuration.step_functions_parameters = Some(StepFunctionsParameters {
                    trace_header: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .step_functions_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.trace_header.clone())
            },
        },
        Member {
            path: "StepFunctionsParameters.InvocationTimeoutSeconds",
            target: Target::StateMachine,
            write: |configuration, value| {
                configuration.step_functions_parameters = Some(StepFunctionsParameters {
                    invocation_timeout_seconds: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .step_functions_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.invocation_timeout_seconds.clone())
            },
        },
        Member {
            path: "HttpParameters.InvocationTimeoutSeconds",
            target: Target::HttpEndpoint,
            write: |configuration, value| {
                configuration.http_parameters = Some(HttpParameters {
                    invocation_timeout_seconds: Some(value.to_string()),
                    ..Default::default()
                });
            },
            read: |configuration| {
                configuration
                    .http_parameters
                    .as_ref()
                    .and_then(|parameters| parameters.invocation_timeout_seconds.clone())
            },
        },
    ]
}

#[tokio::test]
async fn a_refused_configured_value_names_its_own_member_in_the_one_sentence() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus every row is created on", "configured-paths-bus")
        .await;

    for (index, member) in members().into_iter().enumerate() {
        // The value's own form varies with the row, so the sentence is pinned
        // across the forms a value can take rather than against one of them.
        let not_admitted = NOT_ADMITTED[index % NOT_ADMITTED.len()];
        let case = format!("{} carrying {not_admitted:?}", member.path);

        let mut refused = create_subscriber(
            &format!("configured-{index}"),
            &bus,
            Some(&fresh_client_token()),
        );
        refused.invoke_configuration.target_arn = member.target.arn();
        (member.write)(&mut refused.invoke_configuration, not_admitted);

        let (status, body) = wire
            .call::<CreateSubscriber<InMemoryEngine>>(&refused)
            .await;
        assert_eq!(
            status,
            400,
            "case {case:?}: the create must be refused 400, got {status} with {:?}",
            rendered(&body)
        );
        let (code, message) = refusal(&case, &body);
        // The sentence a client reads is written out ONCE in the test tree
        // ([`not_an_expression`]), which is what makes a row's expectation the
        // member's own path and nothing else.
        let wanted = not_an_expression(member.path);
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_INPUT_EXCEPTION, wanted.as_str()),
            "case {case:?}: expected {INVALID_INPUT_EXCEPTION} saying {wanted:?}, got {code:?} \
             saying {message:?}"
        );

        // The same member carrying a text the language DOES admit is served, and
        // the value it was written with is what every later read reports.
        let served_case = format!("{} carrying {ADMITTED:?}", member.path);
        let mut served = create_subscriber(
            &format!("configured-{index}-served"),
            &bus,
            Some(&fresh_client_token()),
        );
        served.invoke_configuration.target_arn = member.target.arn();
        (member.write)(&mut served.invoke_configuration, ADMITTED);

        let created = wire
            .ok::<CreateSubscriber<InMemoryEngine>>(&served_case, &served)
            .await;
        let arn = created.subscriber_arn.clone().unwrap_or_else(|| {
            panic!("case {served_case:?}: the create reports a SubscriberArn")
        });
        let described = wire
            .ok::<DescribeSubscriber<InMemoryEngine>>(
                &served_case,
                &DescribeSubscriberInput {
                    subscriber_arn: arn,
                },
            )
            .await;
        let configuration = described.invoke_configuration.as_ref().unwrap_or_else(|| {
            panic!("case {served_case:?}: the read reports the InvokeConfiguration")
        });
        assert_eq!(
            (member.read)(configuration).as_deref(),
            Some(ADMITTED),
            "case {served_case:?}: the stored value must be the text the create carried, got \
             {configuration:?}"
        );
    }
}
