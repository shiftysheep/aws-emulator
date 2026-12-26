Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__sns__sqs.subscribe-delivery-redrive-and-message-size-limits-rejected
Issue-Key: apigateway__sns__sqs.subscribe-delivery-redrive-and-message-size-limits-rejected|_refused#32|AssertionError|raise AssertionError(f"expected InvalidParameter, but the call was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: f33968744055f439071d896a95ee5426bac11aa5

# SNS Subscribe accepts an invalid DeliveryPolicy throttlePolicy.maxReceivesPerSecond of 0 instead of refusing with InvalidParameter

> _Note: this issue was identified against the code base at commit `f33968744055f439071d896a95ee5426bac11aa5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Subscribe

## Description
Cause 1 of 1: SNS `Subscribe` does not validate the contents of the `DeliveryPolicy` entry of the `Attributes` map, so a delivery policy whose `throttlePolicy.maxReceivesPerSecond` is below the allowed minimum is accepted and persisted instead of being refused.

Failing check ids for this cause: apigateway__sns__sqs.subscribe-delivery-redrive-and-message-size-limits-rejected

AWS: `Subscribe` takes `Attributes` (Smithy: SubscribeInput.Attributes, target SubscriptionAttributesMap) and the model documents `DeliveryPolicy` as "The policy that defines how Amazon SNS retries failed deliveries to HTTP/S endpoints." Subscribe models `InvalidParameterException` (Smithy: Subscribe errors -> InvalidParameterException, errorKind client, httpError 400, awsQueryError code `InvalidParameter`, httpResponseCode 400). AWS parses the supplied DeliveryPolicy JSON and refuses a `throttlePolicy.maxReceivesPerSecond` below 1 — the minimum receive rate is 1 per second, so 0 is out of range. The recorded refusal is HTTP 400, error code `InvalidParameter`, message `Invalid parameter: Attributes Reason: DeliveryPolicy: throttlePolicy.maxReceivesPerSecond must be >= 1`. Message template: the fixed text is `Invalid parameter: Attributes Reason: DeliveryPolicy: ` followed by the policy-member path and its rule, here `throttlePolicy.maxReceivesPerSecond must be >= 1`; the variable part is the offending member path taken from the request's DeliveryPolicy document (and, for other members, the rule/limit the model or AWS documents for that member). No value in the message comes from one particular run. A legal neighbour — the same Subscribe with `throttlePolicy.maxReceivesPerSecond` 1 — is accepted, and `GetSubscriptionAttributes` must read the throttlePolicy back as `{"maxReceivesPerSecond": 1}`.

Emulator: the call is ACCEPTED with HTTP 200 and returns a SubscriptionArn (replay: `expected InvalidParameter, but the call was accepted: {'SubscriptionArn': 'arn:aws:sns:<region>:<account>:<topic>:<uuid>', ... 'HTTPStatusCode': 200 ...}`), so an invalid delivery policy is stored on a live subscription. No InvalidParameter is raised and no 400 is returned. The handler contains no DeliveryPolicy parsing or range check at all — the `Attributes` map is taken verbatim (see Traces for the file).

Why: a client that relies on AWS refusing a malformed delivery policy gets the opposite outcome. Its error-handling path is never exercised (a negative test passes vacuously against the emulator and then fails against AWS), and the client is left holding a subscription ARN for a subscription AWS would never have created — a throttle of 0 receives per second means no delivery, so downstream assertions about delivery, PendingConfirmation and the topic's subscription list are made against state real SNS does not have. Because the refusal also leaves no subscription behind on AWS, the emulator additionally diverges on `ListSubscriptionsByTopic`, which shows the phantom subscription.

Fix: belongs in the `Subscribe` handler's validation of the `Attributes` map — DeliveryPolicy must be parsed and its members range-checked before any subscription is created, raising the modeled `InvalidParameterException` (awsQueryError code `InvalidParameter`, HTTP 400) with the `Invalid parameter: Attributes Reason: DeliveryPolicy: <member path> <rule>` message, and no subscription may be recorded in state when it is refused. The same validation hook is where the sibling `RedrivePolicy` checks belong (the check's later assertion that a `deadLetterTargetArn` in another Region is refused with `Invalid parameter: Attributes Reason: RedrivePolicy: deadLetterTargetArn must be in the same region as the subscription` was never reached, because the run aborted at the DeliveryPolicy acceptance).

Traces: failing check apigateway__sns__sqs.subscribe-delivery-redrive-and-message-size-limits-rejected, assertion at check line 118 (`_refused(lambda: sns.subscribe(TopicArn=at_limit, Protocol="https", Endpoint=endpoint, Attributes=throttle(0), ReturnSubscriptionArn=True))`). Handler: services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/ops/subscribe.rs (880 lines; the only occurrence of "DeliveryPolicy" in the file is in the generated doc comment at line 58 — there is no validation code for it).

## Evidence
Expected (AWS, from the recording): Subscribe(TopicArn=<topic with MaximumMessageSize 262144>, Protocol="https", Endpoint=<https API Gateway stage URL>, Attributes={"DeliveryPolicy": "{\"throttlePolicy\": {\"maxReceivesPerSecond\": 0}}"}, ReturnSubscriptionArn=True) is REFUSED with HTTP 400, Error.Code `InvalidParameter`, Error.Message `Invalid parameter: Attributes Reason: DeliveryPolicy: throttlePolicy.maxReceivesPerSecond must be >= 1`, and ListSubscriptionsByTopic for that topic stays empty.

Actual (emulator): HTTP 200 with a SubscriptionArn. Replay output:
  AssertionError: expected InvalidParameter, but the call was accepted: {'SubscriptionArn': 'arn:aws:sns:us-west-2:000000000000:sim2real-sdr-<id>-at:<uuid>', 'ResponseMetadata': {'RequestId': '<id>', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', ...}, 'RetryAttempts': 0}}
(the account id, topic suffix, uuid, request id and date in the replay line are per-run values, not part of the requirement; the divergence is 200+SubscriptionArn where AWS returns 400 InvalidParameter.)

The control in the same check passes: Subscribe with Protocol="https" on a topic whose MaximumMessageSize is 262145 IS refused correctly, so the gap is specific to DeliveryPolicy content validation, not to Subscribe refusals in general.

## Steps to Reproduce
1. sns.create_topic(Name=<name>, Attributes={"MaximumMessageSize": "262144"}) -> TopicArn T.
2. Create an https endpoint URL (any https endpoint; the check uses an API Gateway REST stage).
3. Call sns.subscribe(TopicArn=T, Protocol="https", Endpoint=<https url>, Attributes={"DeliveryPolicy": json.dumps({"throttlePolicy": {"maxReceivesPerSecond": 0}})}, ReturnSubscriptionArn=True).
   Expected: ClientError with HTTP 400, code `InvalidParameter`, message `Invalid parameter: Attributes Reason: DeliveryPolicy: throttlePolicy.maxReceivesPerSecond must be >= 1`.
   Actual: HTTP 200 and a SubscriptionArn.
4. Call sns.list_subscriptions_by_topic(TopicArn=T).
   Expected: Subscriptions == [] (the refusal created nothing).
   Actual: the phantom subscription from step 3 is listed.
5. Control (must keep working): the same Subscribe with maxReceivesPerSecond 1 is accepted, GetSubscriptionAttributes shows PendingConfirmation "true" and DeliveryPolicy throttlePolicy {"maxReceivesPerSecond": 1}.
