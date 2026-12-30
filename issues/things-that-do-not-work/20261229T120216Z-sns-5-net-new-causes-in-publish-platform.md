Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.message-structure-is-honoured-only-as-lowercase-json sns.publish-by-target-arn-naming-a-queue-rejected-and-the-queue-receives-nothing sns.publish-naming-a-subscription-arn-rejected-and-never-delivered sns.publish-to-a-phone-number-outside-e164-rejected sns.endpoint-deleted-event-reaches-the-application-event-topic sns.endpoint-updated-event-names-the-changed-endpoint-only sns.repeat-create-topic-with-fifo-topic-false-returns-the-standard-topic
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.message-structure-is-honoured-only-as-lowercase-json|_refusal#19|AssertionError|raise AssertionError(f"expected Publish to be refused, it was accepted: {answer!r}")
Issue-Key: sns.publish-by-target-arn-naming-a-queue-rejected-and-the-queue-receives-nothing|run#18|AssertionError|assert got == expected, f"Publish with a queue as TargetArn answered {got!r}, expected {expected!r}"
Issue-Key: sns.publish-naming-a-subscription-arn-rejected-and-never-delivered|run#15|AssertionError|assert got == ("InvalidParameter",
Issue-Key: sns.publish-to-a-phone-number-outside-e164-rejected|run#11|AssertionError|assert got == expected, f"Publish to PhoneNumber {number!r} answered {got!r}, expected {expected!r}"
Issue-Key: sns.endpoint-deleted-event-reaches-the-application-event-topic|run#26|AssertionError|assert shape == {"Type": "EndpointDeleted", "Resource": app_arn, "Service": "SNS"}, (
Issue-Key: sns.endpoint-updated-event-names-the-changed-endpoint-only|run#19|AssertionError|assert shapes and all(sh == want for sh in shapes), (
Issue-Key: sns.repeat-create-topic-with-fifo-topic-false-returns-the-standard-topic|run#17|AssertionError|assert attrs.get("FifoTopic") is None, (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# sns: 5 net-new causes in Publish, platform-application events and topic attributes — unvalidated MessageStructure, NotImplemented TargetArn/PhoneNumber publishes, event Type missing, FifoTopic 'false' reported

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Five net-new causes.

Cause 1 of 5: Publish does not parse the Message when MessageStructure selects per-protocol bodies.
AWS: with MessageStructure 'json' or 'JSON', a Message that is not a JSON document is refused InvalidParameter with the message `Invalid parameter: Message Structure - JSON message body failed to parse` (all fixed text); only 'json' exactly selects the per-protocol body, and 'xml' accepts the same non-JSON text and delivers it verbatim. Smithy (com.amazonaws.sns): Publish declares InvalidParameterException, awsQueryError InvalidParameter, HTTP 400.
Emulator: the publish is accepted (HTTP 200 with a MessageId).
Why: a caller that mis-serializes a per-protocol payload gets a success and a MessageId, and subscribers receive a body SNS would never have accepted.
Fix: the MessageStructure handling in the Publish handler — parse the body when the structure is json/JSON and refuse a parse failure.
Traces: sns.message-structure-is-honoured-only-as-lowercase-json.

Cause 2 of 5: Publish by TargetArn answers NotImplemented instead of validating the ARN.
AWS: a TargetArn that is not a platform endpoint — an SQS queue ARN, or a subscription ARN — is refused InvalidParameter with the message `Invalid parameter: TargetArn` (all fixed text), and nothing is delivered to the named resource.
Emulator: ('NotImplemented', 'operation Publish to a platform endpoint TargetArn is scaffolded but not implemented in this emulator') — so the parameter is never validated and the whole TargetArn publish path is inert. (This is a NotImplemented answered from inside the Publish handler, not a scaffold stub for an unimplemented operation, so it is not covered by a stub issue.)
Why: a client publishing by TargetArn gets an error class AWS never returns (and one most SDK retry/error handling treats differently from a 400 InvalidParameter), and the validation that protects it from addressing the wrong resource does not exist.
Fix: the TargetArn branch of the Publish handler — resolve/validate the ARN and refuse a non-endpoint ARN with InvalidParameter.
Traces: sns.publish-by-target-arn-naming-a-queue-rejected-and-the-queue-receives-nothing, sns.publish-naming-a-subscription-arn-rejected-and-never-delivered.

Cause 3 of 5: Publish by PhoneNumber answers NotImplemented instead of validating the number.
AWS: a PhoneNumber outside E.164 is refused InvalidParameter with `Invalid parameter: PhoneNumber Reason: <value> is not valid to publish to` — fixed text apart from the submitted value.
Emulator: ('NotImplemented', 'operation Publish to a PhoneNumber is scaffolded but not implemented in this emulator').
Why: as above — the wrong error class, and SMS publishes are unvalidated.
Fix: the PhoneNumber branch of the Publish handler.
Traces: sns.publish-to-a-phone-number-outside-e164-rejected.

Cause 4 of 5: platform-application event notifications omit `Type` and mis-spell the update event name.
AWS: the EventEndpointDeleted/EventEndpointUpdated topics receive a message carrying `Type` equal to the event name ('EndpointDeleted' / 'EndpointUpdated'), `Resource` equal to the platform application ARN and `Service` 'SNS'; the update event's EventType is `EndpointUpdated` (recorded behavior only).
Emulator: `Type` is absent (null) in both events, and the update event's EventType reads `EndpointUpdate` (no trailing 'd'). Resource and Service are correct.
Why: a consumer routes on the event's Type/EventType; a missing field and a truncated name mean no handler matches, so endpoint lifecycle events are effectively undeliverable.
Fix: the platform-application event publisher that renders the EndpointDeleted/EndpointUpdated notification bodies.
Traces: sns.endpoint-deleted-event-reaches-the-application-event-topic, sns.endpoint-updated-event-names-the-changed-endpoint-only.

Cause 5 of 5: GetTopicAttributes reports FifoTopic 'false' on a standard topic.
AWS: FifoTopic is present only on FIFO topics; a standard topic — including one created (or re-created) with Attributes {'FifoTopic': 'false'} — has NO FifoTopic key in GetTopicAttributes' Attributes map.
Emulator: the attribute is present with the value 'false'.
Why: callers test for the attribute's PRESENCE to decide whether a topic is FIFO (and whether MessageGroupId/MessageDeduplicationId are required); a materialised 'false' makes a standard topic look FIFO-aware and breaks that test.
Fix: the topic-attribute projection in GetTopicAttributes — omit FifoTopic unless the topic is FIFO.
Traces: sns.repeat-create-topic-with-fifo-topic-false-returns-the-standard-topic.

## Evidence
Cause 1: Publish(Message='not a json document', MessageStructure='json'|'JSON') returned {'MessageId': '<uuid>', ... 'HTTPStatusCode': 200}; expected ('InvalidParameter', 'Invalid parameter: Message Structure - JSON message body failed to parse').
Cause 2: "Publish with a queue as TargetArn answered ('NotImplemented', 'operation Publish to a platform endpoint TargetArn is scaffolded but not implemented in this emulator'), expected ('InvalidParameter', 'Invalid parameter: TargetArn')"; same answer for a subscription ARN.
Cause 3: "Publish to PhoneNumber '<value>' answered ('NotImplemented', 'operation Publish to a PhoneNumber is scaffolded but not implemented in this emulator'), expected ('InvalidParameter', 'Invalid parameter: PhoneNumber Reason: <value> is not valid to publish to')".
Cause 4: "the EndpointDeleted event carried {'Type': None, 'Resource': '<app arn>', 'Service': 'SNS'}"; "the events naming the changed endpoint carried [{'EventType': 'EndpointUpdate', 'Type': None, ...}], expected {'EventType': 'EndpointUpdated', 'Type': 'EndpointUpdated', ...}".
Cause 5: "a standard topic reported FifoTopic='false'; expected it absent".

## Steps to Reproduce
Cause 1: sns.publish(TopicArn=<topic>, Message='not a json document', MessageStructure='json') — expect InvalidParameter.
Cause 2: sns.publish(TargetArn=<an SQS queue ARN>, Message=...) and sns.publish(TargetArn=<a subscription ARN>, Message=...) — expect InvalidParameter 'Invalid parameter: TargetArn' and no delivery.
Cause 3: sns.publish(PhoneNumber='not-a-number', Message=...) — expect InvalidParameter naming the value.
Cause 4: create a BAIDU platform application with EventEndpointDeleted/EventEndpointUpdated topics, create an endpoint, change an endpoint attribute and delete the endpoint; read the notifications' Type/EventType/Resource/Service.
Cause 5: sns.create_topic(Name=<name>) then sns.create_topic(Name=<name>, Attributes={'FifoTopic':'false'}); GetTopicAttributes must not contain a FifoTopic key.
