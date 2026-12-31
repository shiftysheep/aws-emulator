Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chatbot__sns.chime-webhook-configuration-subscribes-and-releases-its-topic chatbot__sns.chime-webhook-shared-topic-keeps-subscription-until-last-configuration-deleted chatbot__sns.chime-webhook-update-moves-subscription-to-new-topic chatbot__sns.chime-webhook-update-non-sns-arn-rejected-subscription-kept
Issue-Key: chatbot__sns.chime-webhook-configuration-subscribes-and-releases-its-topic|_poll#23|AssertionError|raise AssertionError(f"{what} within {cap:.0f}s; last read {value!r}")
Issue-Key: chatbot__sns.chime-webhook-shared-topic-keeps-subscription-until-last-configuration-deleted|_poll#12|AssertionError|raise AssertionError(f"{what} within {cap:.0f}s; last read {value!r}")
Issue-Key: chatbot__sns.chime-webhook-update-moves-subscription-to-new-topic|_poll#13|AssertionError|raise AssertionError(f"{what} within {cap:.0f}s; last read {value!r}")
Issue-Key: chatbot__sns.chime-webhook-update-non-sns-arn-rejected-subscription-kept|_poll#12|AssertionError|raise AssertionError(f"{what} within {cap:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.chatbot#WheatleyOrchestration_20171011 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 6ad3be46a44a0c6bd2694636639ff6bdb541d676

# AWS Chatbot Chime webhook configurations never subscribe the chat service endpoint to their SNS topics

> _Note: this issue was identified against the code base at commit `6ad3be46a44a0c6bd2694636639ff6bdb541d676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChimeWebhookConfiguration

## Description
Cause 1 of 1: a Chime webhook configuration is stored but its `SnsTopicArns` are never wired to Amazon SNS, so no chat subscription is ever created on the named topics (and consequently none is ever shared, moved or released).

Failing check ids for this cause: chatbot__sns.chime-webhook-configuration-subscribes-and-releases-its-topic, chatbot__sns.chime-webhook-shared-topic-keeps-subscription-until-last-configuration-deleted, chatbot__sns.chime-webhook-update-moves-subscription-to-new-topic, chatbot__sns.chime-webhook-update-non-sns-arn-rejected-subscription-kept.

AWS: Smithy (services/service-com-amazonaws-chatbot-wheatleyorchestration-20171011/smithy-model/com-amazonaws-chatbot-wheatleyorchestration-20171011.json) — CreateChimeWebhookConfiguration.SnsTopicArns (SnsTopicArnList) is **required** and documented as "The Amazon Resource Names (ARNs) of the SNS topics that deliver notifications to AWS Chatbot"; UpdateChimeWebhookConfiguration takes the same member and models InvalidParameterException (400) / ResourceNotFoundException (404); DeleteChimeWebhookConfiguration models ResourceNotFoundException (404). The model declares no shape for the subscription itself, so the delivery wiring is recorded behavior only: on a successful create, AWS Chatbot subscribes its own HTTPS receiver to EACH topic named in SnsTopicArns. The recordings show that subscription as Protocol `https`, an Endpoint whose host's first three labels are `global.sns-api.chatbot`, a SubscriptionArn of the form `<topic ARN>:<UUID>` (the topic's own ARN plus a 36-character, 4-hyphen UUID), already confirmed (GetSubscriptionAttributes `PendingConfirmation` = "false"), and Owner equal to the topic's account. The recordings further show: two configurations naming ONE topic share a SINGLE subscription (its SubscriptionArn is unchanged while at least one configuration still names the topic); deleting a configuration removes the chat subscription only when it was the last one naming that topic; an update that replaces SnsTopicArns moves the chat subscription to the newly named topic; and an update whose SnsTopicArns names a non-SNS ARN is refused and the existing subscription is left in place. All of these variable parts (topic ARN, account, UUID, host) come from the request and the emulator's state — only the three leading host labels, the `https` protocol and the `PendingConfirmation` value "false" are fixed.

Emulator: CreateChimeWebhookConfiguration answers 200 with a correctly minted `ChatConfigurationArn` (`arn:aws:chatbot::<account>:chat-configuration/chime-webhook/<name>`) and persists the record, but ListSubscriptionsByTopic on every named topic keeps returning an empty list — the replay reports `the topic never showed a confirmed chat subscription within 5s; last read []` and `no confirmed chat subscription reached arn:aws:sns:<region>:<account>:<topic> within 5s; last read []` for all four checks. services/service-com-amazonaws-chatbot-wheatleyorchestration-20171011/src/ops/create_chime_webhook_configuration.rs:172-252 builds a `ChimeWebhookConfigRecord` (copying `input.sns_topic_arns` verbatim at line 232) and inserts it into the store; nothing in the handler calls SNS Subscribe. The delete and update handlers have no corresponding Unsubscribe/move, so the whole subscription lifecycle is absent rather than merely delayed.

Why: a client that configures Chatbot and then verifies delivery wiring through SNS sees a topic with no subscriber, so nothing published to the topic is ever delivered to the chat channel. A client that manages shared topics cannot observe the refcounted lifecycle AWS exposes (one shared subscription, released only with the last configuration), and a client that moves a configuration to a new topic sees neither the new subscription nor the removal of the old one. The configuration looks ENABLED and describes correctly while delivering nothing — a silent, undetectable break.

Fix: the operation's handler and its state. create_chime_webhook_configuration.rs must, after the record is stored, Subscribe the chat receiver HTTPS endpoint to each ARN in `SnsTopicArns` (already-confirmed, so GetSubscriptionAttributes reports PendingConfirmation "false"), reaching SNS through the same in-process client seam the RDS front door uses for its event notifications (`service_common::sns_client`); crate::state must hold the per-topic reference so two configurations on one topic share one subscription; delete_chime_webhook_configuration.rs must Unsubscribe only when it drops the last reference to a topic; update_chime_webhook_configuration.rs must move the subscription when SnsTopicArns changes and leave it untouched when the update is refused.

Traces: the four chatbot__sns checks listed above; all four fail at the first poll for a confirmed chat subscription on a freshly created configuration's topic.

## Evidence
Expected (AWS): after CreateChimeWebhookConfiguration succeeds, ListSubscriptionsByTopic(TopicArn=<topic>) reports one subscription with Protocol="https", Endpoint host beginning `global.sns-api.chatbot.`, SubscriptionArn = "<topic ARN>:<uuid>", TopicArn = <topic>, and GetSubscriptionAttributes reports PendingConfirmation="false", Owner=<account>. Deleting the configuration removes it (when it is the last one naming the topic).

Actual (emulator): ListSubscriptionsByTopic keeps returning []. Replay details:
- chime-webhook-configuration-subscribes-and-releases-its-topic: AssertionError: the topic never showed a confirmed chat subscription within 5s; last read []
- chime-webhook-shared-topic-keeps-subscription-until-last-configuration-deleted: AssertionError: no confirmed chat subscription reached arn:aws:sns:us-west-2:<account>:sim2real-xsvc-alerts-<id> within 5s; last read []
- chime-webhook-update-moves-subscription-to-new-topic: same assertion, last read []
- chime-webhook-update-non-sns-arn-rejected-subscription-kept: same assertion, last read []

The create itself succeeds (HTTP 200, ChatConfigurationArn matches arn:aws:chatbot::<account>:chat-configuration/chime-webhook/<name>), so the gap is purely the missing SNS wiring. Handler: services/service-com-amazonaws-chatbot-wheatleyorchestration-20171011/src/ops/create_chime_webhook_configuration.rs:226-251 stores sns_topic_arns and returns, with no SNS call anywhere in the handler.

## Steps to Reproduce
1. sns.create_topic(Name=<topic-name>) -> TopicArn.
2. iam.create_role(...) with a chatbot.amazonaws.com trust policy -> RoleArn.
3. chatbot.create_chime_webhook_configuration(WebhookDescription=..., WebhookUrl="https://hooks.chime.aws/incomingwebhooks/<id>?token=<tok>", SnsTopicArns=[TopicArn], IamRoleArn=RoleArn, ConfigurationName=<name>, LoggingLevel="NONE") -> 200 with ChatConfigurationArn.
4. Poll sns.list_subscriptions_by_topic(TopicArn=TopicArn) and filter for endpoints whose host labels start with global.sns-api.chatbot.
   Expected: exactly one https subscription, SubscriptionArn = "<TopicArn>:<uuid>", PendingConfirmation "false".
   Actual: [] forever.
5. Also: create a second configuration naming the same topic and delete the first (expected: the one shared subscription is unchanged); update a configuration's SnsTopicArns to a second topic (expected: the subscription moves); delete the last configuration (expected: the subscription goes).
