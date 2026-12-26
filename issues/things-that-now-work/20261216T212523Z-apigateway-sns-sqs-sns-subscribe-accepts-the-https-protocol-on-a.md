Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__sns__sqs.subscribe-delivery-redrive-and-message-size-limits-rejected
Issue-Key: apigateway__sns__sqs.subscribe-delivery-redrive-and-message-size-limits-rejected|_refused#25|AssertionError|raise AssertionError(f"expected InvalidParameter, but the call was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# SNS Subscribe accepts the https protocol on a topic whose MaximumMessageSize exceeds 262144 bytes

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Subscribe

## Description
Cause 1 of 1: Subscribe does not validate the protocol against the topic's MaximumMessageSize.

AWS: a topic may be created with MaximumMessageSize above 262144, but only queue-style protocols can carry messages that large. Subscribing the https protocol to such a topic is refused with error code InvalidParameter and the message 'Invalid parameter: MaximumMessageSize greater than 262144 bytes is not supported for the following protocol: [https]', and no subscription is left on the topic; the sqs protocol on the same topic is accepted. The fixed text is 'Invalid parameter: MaximumMessageSize greater than 262144 bytes is not supported for the following protocol: [...]' with the limit 262144 and the offending protocol name as its variable parts (recorded behavior only for the exact wording).

Emulator: the Subscribe answers 200 and returns a SubscriptionArn on the over-sized topic, so the refusal class is missing and a subscription that AWS never creates exists.

Why: a client wires an https endpoint to a topic AWS would refuse, discovers it only in production, and any code branching on InvalidParameter never runs.

Fix: the protocol/MaximumMessageSize compatibility validation in the sns Subscribe handler.

Traces: the failing check below.

## Evidence
Expected: ('InvalidParameter', 'Invalid parameter: MaximumMessageSize greater than 262144 bytes is not supported for the following protocol: [https]') with no subscription left on the topic.
Actual: AssertionError: expected InvalidParameter, but the call was accepted: {'SubscriptionArn': 'arn:aws:sns:us-west-2:000000000000:<topic>-over:f72b947c-...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.

## Steps to Reproduce
1. CreateTopic with Attributes={'MaximumMessageSize': '262145'} and confirm GetTopicAttributes reads it back.
2. Deploy a REST API stage whose only method requires AWS_IAM, to serve as the https endpoint.
3. Subscribe(TopicArn=<the topic>, Protocol='https', Endpoint=<stage url>, ReturnSubscriptionArn=True).
4. Observe a 200 with a SubscriptionArn instead of the InvalidParameter refusal.
