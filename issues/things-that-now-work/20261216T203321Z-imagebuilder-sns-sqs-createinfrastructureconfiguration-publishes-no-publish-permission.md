Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: imagebuilder__sns__sqs.infrastructure-configuration-on-a-topic-denying-the-caller-publish-rejected
Issue-Key: imagebuilder__sns__sqs.infrastructure-configuration-on-a-topic-denying-the-caller-publish-rejected|_until_validated#21|AssertionError|raise AssertionError(f"no validation message arrived in {budget_s}s; saw {seen!r}")
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# imagebuilder__sns__sqs: CreateInfrastructureConfiguration publishes no publish-permission validation message, so a topic denying the caller Publish is accepted

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInfrastructureConfiguration

## Description
Cause 1 of 1: CreateInfrastructureConfiguration does not probe its snsTopicArn with a Publish, so neither the validation message nor the refusal that a denying topic policy produces ever appears.
AWS: an infrastructure configuration naming snsTopicArn (Smithy: CreateInfrastructureConfiguration.snsTopicArn, pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$) is validated by Image Builder publishing a message to that topic; an SQS queue subscribed to the topic observes a body carrying the fixed name "EC2 Image Builder: CreateInfrastructureConfiguration - Validating caller SNS Topic publish permissions." (recorded behavior only). That publish is what makes a topic policy denying the caller sns:Publish refuse the create instead of letting it through.
Emulator: no message arrives at the subscribed queue within the 20 s budget (the replay saw an empty list), i.e. the validation publish is not performed at all.
Why: a client cannot tell a topic it may publish to from one it may not — the configuration is stored either way — and anything watching the topic for Image Builder's own validation event sees nothing.
Fix: the snsTopicArn handling of the CreateInfrastructureConfiguration handler — perform the cross-service Publish (and turn its denial into the create's refusal) before storing the configuration. Related: the sibling cause filed for iam__imagebuilder__sns__sqs is the same missing publish observed through a different check; both must be closed by the same handler change.
Traces: imagebuilder__sns__sqs.infrastructure-configuration-on-a-topic-denying-the-caller-publish-rejected.

## Evidence
Expected: the subscribed queue receives the validation message {'name': 'EC2 Image Builder: CreateInfrastructureConfiguration - Validating caller SNS Topic publish permissions.'}; actual: AssertionError "no validation message arrived in 20.0s; saw []".

## Steps to Reproduce
Replay imagebuilder__sns__sqs.infrastructure-configuration-on-a-topic-denying-the-caller-publish-rejected: create an SNS topic with an SQS queue subscribed, then CreateInfrastructureConfiguration naming the topic and poll the queue for the validation message.
