Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sns.deploy-subscription-declared-arn-is-not-applied-and-getatt-serves-the-minted-arn cloudformation__sns.deploy-subscription-getatt-endpoint-rejected-while-its-getatt-arn-twin-deploys cloudformation__sns.deploy-topic-inline-policy-tags-added-on-update-rejected-and-policy-kept
Issue-Key: cloudformation__sns.deploy-subscription-declared-arn-is-not-applied-and-getatt-serves-the-minted-arn|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__sns.deploy-subscription-getatt-endpoint-rejected-while-its-getatt-arn-twin-deploys|run#21|AssertionError|assert status == "ROLLBACK_COMPLETE", f"the GetAtt Endpoint stack ended {status!r}"
Issue-Key: cloudformation__sns.deploy-topic-inline-policy-tags-added-on-update-rejected-and-policy-kept|run#17|AssertionError|assert rows == [], f"the update should not be refused by pre-deployment validation: {rows!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# cloudformation__sns: 3 net-new causes — a declared read-only Subscription Arn rolls the stack back, an unsupported Fn::GetAtt attribute deploys, and TopicInlinePolicy Tags are refused by pre-deployment validation on UPDATE

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three net-new causes in CloudFormation's SNS subscription surface.

Cause 1 of 3: REOPENS 20261127T225047Z-cloudformation-sns-4-net-new-causes-declared-read.md: its fix left the call refused. A template that sets the read-only `Arn` property of AWS::SNS::Subscription rolls the whole stack back instead of being accepted with the declared value discarded.
AWS: `Arn` on AWS::SNS::Subscription is a read-only/service-assigned member (the CloudFormation resource reference lists it under return values, not properties). A template that supplies it is accepted; the declared value is ignored, the stack reaches CREATE_COMPLETE, and Fn::GetAtt Arn, Ref and the PhysicalResourceId all carry the subscription ARN SNS minted under the topic (recorded behavior only).
Emulator: the stack settles ROLLBACK_COMPLETE with the Subscription CREATE_FAILED. The earlier fix stripped read-only members for AWS::SNS::Topic (TopicArn) and AWS::SNS::TopicPolicy (Id) only; AWS::SNS::Subscription still refuses them.
Why: templates emitted by CDK/SAM, or round-tripped out of a stack read, commonly carry read-only members; against the emulator such a deploy fails outright and a caller cannot distinguish a real template error from a harmless one.
Fix: the input projection of the AWS::SNS::Subscription handler — strip read-only members before validation, the way the Topic/TopicPolicy handlers now do.
Traces: cloudformation__sns.deploy-subscription-declared-arn-is-not-applied-and-getatt-serves-the-minted-arn.

Cause 2 of 3: Fn::GetAtt naming an attribute the resource type does not return is not refused.
AWS: `Endpoint` is not a GetAtt attribute of AWS::SNS::Subscription. A stack whose Outputs read Fn::GetAtt [Inbox, Endpoint] fails and settles ROLLBACK_COMPLETE; the stack's own ROLLBACK_IN_PROGRESS event names the attribute and the resource type (both the strings `Endpoint` and `AWS::SNS::Subscription` appear in ResourceStatusReason), the topic and subscription it created are deleted again, and the rolled-back stack serves no Outputs (recorded behavior only).
Emulator: the same stack reaches CREATE_COMPLETE — the unknown attribute is resolved (or silently emptied) instead of failing the stack.
Why: a template with a typo'd or non-existent attribute deploys against the emulator and serves an Output AWS would never produce, so the template is validated nowhere and the divergence surfaces only in production.
Fix: the Fn::GetAtt resolution in the template engine — refuse an attribute a resource type's schema does not declare, and attribute the failure to the resource in the rollback reason.
Traces: cloudformation__sns.deploy-subscription-getatt-endpoint-rejected-while-its-getatt-arn-twin-deploys.

Cause 3 of 3: on an UPDATE, pre-deployment property validation refuses an unsupported property that AWS only catches during the resource's own update.
AWS: adding a `Tags` property to an AWS::SNS::TopicInlinePolicy in an UpdateStack produces NO pre-deployment validation row (DescribeStackEvents' hook/validation rows are empty); the update proceeds, the Grant resource logs UPDATE_FAILED and the stack rolls back to UPDATE_ROLLBACK_COMPLETE with the resource rows ('Grant', 'UPDATE_FAILED') then ('Grant', 'UPDATE_COMPLETE'), leaving the prior statement in place (recorded behavior only).
Emulator: the update is refused by pre-deployment validation, which emits the row ('Grant', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Unsupported property [Tags]', '/Resources/Grant/Properties/Tags').
Why: a client that reads the validation rows to tell a pre-flight refusal from a resource-level failure sees the wrong class, and the resource-level UPDATE_FAILED/UPDATE_COMPLETE event pair AWS writes never appears. A related fixed issue (20261127T225047Z) required this property to be refused at CREATE; this cause is about the UPDATE path, where AWS does not run that validation.
Fix: the pre-deployment property-validation stage of UpdateStack — restrict schema property validation to the paths AWS validates pre-deployment and let the resource handler fail the update.
Traces: cloudformation__sns.deploy-topic-inline-policy-tags-added-on-update-rejected-and-policy-kept.

## Evidence
Cause 1: "stack ended 'ROLLBACK_COMPLETE': [('sim2real-xsvc-subarnro-<id>', 'CREATE_FAILED'), ('sim2real-xsvc-subarnro-<id>', 'ROLLBACK_COMPLETE')]" — expected CREATE_COMPLETE with GetAtt Mailer.Arn serving a minted <topic-arn>:<uuid>.
Cause 2: "the GetAtt Endpoint stack ended 'CREATE_COMPLETE'" — expected ROLLBACK_COMPLETE with a reason naming Endpoint and AWS::SNS::Subscription.
Cause 3: "the update should not be refused by pre-deployment validation: [('Grant', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Unsupported property [Tags]', '/Resources/Grant/Properties/Tags')]" — expected no validation rows and resource rows [('Grant','UPDATE_FAILED'), ('Grant','UPDATE_COMPLETE')].

## Steps to Reproduce
Cause 1: CreateStack with an AWS::SNS::Topic and an AWS::SNS::Subscription whose Properties include "Arn": {"Fn::Sub": "${Topic}:<some-uuid>"} — expect CREATE_COMPLETE, the declared Arn discarded, and GetAtt/Ref/PhysicalResourceId all equal to the minted subscription ARN.
Cause 2: CreateStack with the same topic+subscription template whose Outputs read {"Fn::GetAtt": ["Inbox", "Endpoint"]} — expect ROLLBACK_COMPLETE naming Endpoint and AWS::SNS::Subscription, no Outputs, and the topic deleted.
Cause 3: deploy a topic plus AWS::SNS::TopicInlinePolicy, then UpdateStack with the same template plus a Tags property on the inline policy — expect no PROPERTY_VALIDATION row, UPDATE_ROLLBACK_COMPLETE, and the original statement id still on the topic.
