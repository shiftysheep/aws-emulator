Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo
Issue-Key: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo|run#20|AssertionError|assert attribute == _ATTRIBUTE, f"the create message's EC2ImageBuilder attribute read {attribute!r}"
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.imagebuilder#imagebuilder com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9324cf0d27c532546fdadde16ba812fa16b485c0

# iam__imagebuilder__sns__sqs: the Image Builder SNS topic-validation publish carries no EC2ImageBuilder message attribute

> _Note: this issue was identified against the code base at commit `9324cf0d27c532546fdadde16ba812fa16b485c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInfrastructureConfiguration

## Description
Cause 1 of 1: the topic publish-permission validation notification Image Builder publishes for CreateInfrastructureConfiguration (and UpdateInfrastructureConfiguration) is published with NO message attributes, so the EC2ImageBuilder attribute every Image Builder validation notification carries is absent. Failing check: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo.

AWS: when an infrastructure configuration names snsTopicArn (Smithy: CreateInfrastructureConfiguration.snsTopicArn / UpdateInfrastructureConfiguration.snsTopicArn — the member documents "Image Builder validates the topic when you create or update the configuration. You must have permission to publish to the topic"), Image Builder publishes a validation notification to that topic. Recorded behavior only (the notification body and its attributes are not modeled): the notification published on the caller's behalf carries a single message attribute named EC2ImageBuilder of Type "String" with Value "Validating SNS Topic publish permissions", alongside a body whose name is "EC2 Image Builder: <Operation> - Validating caller SNS Topic publish permissions." (the operation name is the only variable part of the body; the attribute's key, type and value are fixed text for this event class, nothing in them comes from the request or from state). A queue subscribed to the topic therefore receives an envelope whose MessageAttributes map contains that one entry.

Emulator: the publish now reaches the subscribed queue and its TopicArn is correct, but the SNS envelope carries no MessageAttributes at all — the check reads MessageAttributes["EC2ImageBuilder"] as None and fails with AssertionError "the create message's EC2ImageBuilder attribute read None". Because the create-side assertion fails first, the identical update-side assertion (same attribute on the UpdateInfrastructureConfiguration validation notification) is never reached, but it is served by the same publish helper and is the same cause.

Note: this is NOT covered by the open issue 20261216T203321Z-iam-imagebuilder-sns-sqs-createinfrastructureconfiguration-never-publishes-the.md, whose replay key is the earlier "no message ... reached the subscribed queue within the wait" failure (the publish not happening at all); that part now works and the suite did not mark this check as owned by it. The divergence reported here is the attribute-less envelope that the publish produces.

Why: a client that filters or routes Image Builder notifications on the EC2ImageBuilder message attribute — an SNS subscription filter policy keyed on it, or a consumer that distinguishes the permission-probe notification from real build notifications by that attribute — sees no attribute, so the filter policy drops the message (or the consumer misclassifies it) and the topic/policy validation the publish exists to demonstrate is unobservable.

Fix: the publish issued by the shared topic-validation helper used by the infrastructure-configuration handlers — it must set the request's MessageAttributes (EC2ImageBuilder = String "Validating SNS Topic publish permissions") in addition to the message body, for both the create and the update call sites.

Traces: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo; the publish is made from crate::state::validate_sns_topic, called at services/service-com-amazonaws-imagebuilder-imagebuilder/src/ops/create_infrastructure_configuration.rs:377-379 (and the corresponding call in update_infrastructure_configuration.rs).

## Evidence
Expected (AWS): the envelope the subscribed SQS queue receives for the CreateInfrastructureConfiguration validation notification has MessageAttributes {"EC2ImageBuilder": {"Type": "String", "Value": "Validating SNS Topic publish permissions"}} (fixed key/type/value for this event class) together with the body {"name": "EC2 Image Builder: CreateInfrastructureConfiguration - Validating caller SNS Topic publish permissions."}.
Actual (emulator): the body and TopicArn match, but the envelope carries no MessageAttributes — check_iam__imagebuilder__sns__sqs_infrastructure_configuration_topic_check_publishes_and_refuses_fifo.py line 193: AssertionError: the create message's EC2ImageBuilder attribute read None.

## Steps to Reproduce
Replay iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo: create a standard SNS topic plus an SQS queue subscribed to it (queue policy allowing sns.amazonaws.com from that topic), create an IAM role and same-named instance profile EC2 may assume, call CreateInfrastructureConfiguration with snsTopicArn set to the standard topic, then ReceiveMessage from the queue and inspect the SNS envelope's MessageAttributes for the EC2ImageBuilder entry. Repeat with UpdateInfrastructureConfiguration naming the same topic.
