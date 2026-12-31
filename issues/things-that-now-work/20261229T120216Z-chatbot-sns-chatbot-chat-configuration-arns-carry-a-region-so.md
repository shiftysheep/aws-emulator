Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chatbot__sns.chime-webhook-configuration-subscribes-and-releases-its-topic chatbot__sns.chime-webhook-shared-topic-keeps-subscription-until-last-configuration-deleted chatbot__sns.chime-webhook-update-moves-subscription-to-new-topic chatbot__sns.chime-webhook-update-non-sns-arn-rejected-subscription-kept
Issue-Key: chatbot__sns.chime-webhook-configuration-subscribes-and-releases-its-topic|run#22|AssertionError|assert config_arn == want_config, (
Issue-Key: chatbot__sns.chime-webhook-shared-topic-keeps-subscription-until-last-configuration-deleted|configure#11|AssertionError|assert arn == want, f"configuration {name!r} came back as ARN {arn!r}, expected {want!r}"
Issue-Key: chatbot__sns.chime-webhook-update-moves-subscription-to-new-topic|configure#12|AssertionError|assert arn == want, f"configuration {name!r} came back as ARN {arn!r}, expected {want!r}"
Issue-Key: chatbot__sns.chime-webhook-update-non-sns-arn-rejected-subscription-kept|configure#11|AssertionError|assert arn == want, f"configuration {name!r} came back as ARN {arn!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.chatbot#WheatleyOrchestration_20171011 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# chatbot: chat-configuration ARNs carry a Region, so every Chime webhook configuration ARN is wrong (1 cause)

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChimeWebhookConfiguration

## Description
Cause 1 of 1: the ARN AWS Chatbot mints for a chat configuration includes a Region field, where AWS leaves that field empty.

AWS: AWS Chatbot is a global (partition-scoped) service and its chat-configuration ARNs have an EMPTY region segment: arn:<partition>:chatbot::<account-id>:chat-configuration/chime-webhook/<configuration-name>. The fixed text is the literal ARN frame `arn:`, `:chatbot::`, `:chat-configuration/chime-webhook/`; the variable parts are the partition, the caller's account id and the ConfigurationName from the request (recorded behavior only — the on-disk Smithy model constrains ChatConfigurationArn only as a string, it does not state the frame).
Emulator: CreateChimeWebhookConfiguration answers arn:aws:chatbot:<region>:<account>:chat-configuration/chime-webhook/<name> — the Region is interpolated into the segment AWS leaves empty.
Why: the ARN is the handle for every later call (DescribeChimeWebhookConfigurations, UpdateChimeWebhookConfiguration, DeleteChimeWebhookConfiguration) and for IAM policies and CloudFormation references. A client that constructs or compares the documented global ARN never matches the emulator's, and an ARN copied out of the emulator is not a valid Chatbot ARN in AWS. Four checks fail on this one value before they can exercise any topic-subscription behavior, so the whole Chatbot/SNS subscription lifecycle is unverifiable.
Fix: the ARN minting in the Chime-webhook configuration handler (and the same ARN builder used by the other chat-configuration kinds) — emit an empty region segment for chatbot ARNs.
Traces: all four chatbot__sns checks listed under trace_ids fail at the first assertion on the returned ChatConfigurationArn.

## Evidence
chatbot__sns.chime-webhook-configuration-subscribes-and-releases-its-topic: "configuration ARN was 'arn:aws:chatbot:us-west-2:000000000000:chat-configuration/chime-webhook/<name>', expected 'arn:aws:chatbot::000000000000:chat-configuration/chime-webhook/<name>'". The other three checks fail with the same diff in their own configure() helper ("came back as ARN ... expected ..."). The host/account/name values differ per run; the requirement is the empty region segment.

## Steps to Reproduce
1. chatbot.create_chime_webhook_configuration(ConfigurationName=<name>, IamRoleArn=<role>, SnsTopicArns=[<topic>], WebhookDescription=..., WebhookUrl=...).
2. Read ChatConfigurationArn from the response.
3. Expect arn:aws:chatbot::<account>:chat-configuration/chime-webhook/<name> (no region); the emulator returns arn:aws:chatbot:<region>:<account>:chat-configuration/chime-webhook/<name>.
