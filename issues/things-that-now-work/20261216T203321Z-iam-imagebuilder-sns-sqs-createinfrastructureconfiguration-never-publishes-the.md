Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo
Issue-Key: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo|_await_body#17|AssertionError|raise AssertionError(f"no message {wanted!r} reached the subscribed queue within the wait")
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.imagebuilder#imagebuilder com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# iam__imagebuilder__sns__sqs: CreateInfrastructureConfiguration never publishes the SNS topic publish-permission validation message

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInfrastructureConfiguration

## Description
Cause 1 of 1: CreateInfrastructureConfiguration does not exercise the caller's publish permission on snsTopicArn, so no validation notification is published to the topic.
AWS: when an infrastructure configuration names snsTopicArn (Smithy: CreateInfrastructureConfiguration.snsTopicArn), Image Builder validates that it can publish to that topic by publishing a validation message to it; a queue subscribed to the topic receives a message whose body carries the fixed name "EC2 Image Builder: CreateInfrastructureConfiguration - Validating caller SNS Topic publish permissions." (recorded behavior only — not modeled). The name text is fixed for this event class; nothing in it is per-request.
Emulator: the create is accepted but nothing is ever published — the subscribed SQS queue receives no message within the check's wait, so the validation probe does not exist.
Why: a client that observes the validation publish (to confirm the topic and its policy are usable before a build runs, or that subscribes a queue to collect Image Builder notifications) sees an empty topic and cannot distinguish a usable topic from an unusable one; the same missing probe is why a topic whose policy denies the caller is accepted at all.
Fix: the snsTopicArn handling of the CreateInfrastructureConfiguration handler — the cross-service Publish to the named topic, performed before the configuration is stored.
Traces: iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo.

## Evidence
Expected: a message reaching the subscribed queue with {'name': 'EC2 Image Builder: CreateInfrastructureConfiguration - Validating caller SNS Topic publish permissions.'}; actual: AssertionError "no message {'name': 'EC2 Image Builder: CreateInfrastructureConfiguration - Validating caller SNS Topic publish permissions.'} reached the subscribed queue within the wait" (no message at all).

## Steps to Reproduce
Replay iam__imagebuilder__sns__sqs.infrastructure-configuration-topic-check-publishes-and-refuses-fifo: create a standard SNS topic, subscribe an SQS queue to it, create an instance profile, then CreateInfrastructureConfiguration with snsTopicArn set and poll the queue for the validation message.
