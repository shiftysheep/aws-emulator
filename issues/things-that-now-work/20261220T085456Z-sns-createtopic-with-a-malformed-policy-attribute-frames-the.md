Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.create-topic-invalid-attribute-creates-nothing
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.create-topic-invalid-attribute-creates-nothing|run#7|AssertionError|assert message == "Invalid parameter: Policy Error: null", f"unexpected message for a malformed Policy at create: {message!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 493e1f60b94968fcc3fba0d53b9083da2a459eae

# CreateTopic with a malformed Policy attribute frames the refusal with the 'Attributes Reason:' member prefix instead of AWS's bare 'Invalid parameter: Policy Error: null'

> _Note: this issue was identified against the code base at commit `493e1f60b94968fcc3fba0d53b9083da2a459eae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopic

## Description
Cause 1 of 1: the message SNS words for a Policy attribute that does not parse as JSON is carried under the generic member frame, so the refusal sentence diverges from AWS's. Failing check id: sns.create-topic-invalid-attribute-creates-nothing.

AWS: CreateTopic with Attributes={"Policy": "<not JSON>"} is refused HTTP 400, query error code InvalidParameter (Smithy: CreateTopic errors include InvalidParameterException, errorKind client, httpError 400, awsQueryError code InvalidParameter, httpResponseCode 400 — model path services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json). The model does not state the message text; recorded behavior only: the refusal message is `Invalid parameter: <AttributeName> Error: null`, i.e. for this attribute exactly `Invalid parameter: Policy Error: null`. Fixed text: the leading `Invalid parameter: ` and the trailing ` Error: null`; the only variable part is the attribute name taken from the request's Attributes key (`Policy` here). AWS does NOT interpose the `Attributes Reason: ` member frame for this parse failure, even though the value arrived in the Attributes map and even though other CreateTopic attribute refusals (e.g. MaximumMessageSize out of range) ARE framed that way.

Emulator: answers InvalidParameter (code and 400 status are correct) but with the message `Invalid parameter: Attributes Reason: Policy Error: null` — the member frame `Attributes Reason: ` is inserted between the `Invalid parameter: ` prefix and the sentence.

Why: a client that classifies or asserts on the refusal text — error-message assertions in deployment tooling, policy-authoring UIs that surface the reason verbatim, log-based alerting on SNS policy rejections — reads a different reason string from the emulator than from AWS for the same bad request, so a test suite or parser calibrated against AWS fails against the emulator. The surrounding behavior (nothing is created, the same name then creates normally) could not be observed because the check stops at this assertion.

Fix: belongs in the shared topic-attribute validation that builds this sentence — the Policy branch must word the whole-sentence refusal for a document that fails to parse WITHOUT the AttributeMember member frame (it must read `Invalid parameter: <name> Error: null` whether the value arrived in the Attributes map on CreateTopic/SetTopicAttributes or by name), while leaving the other Policy-branch refusals and the framed refusals of the other attributes as they are. CreateTopic's handler itself only forwards the message it is given.

Not covered by the open SNS bundle 20261216T215331Z-sns-6-net-new-causes-an-explicit-topic.md, which carries other SNS causes and not this replay key.

## Evidence
Check sns.create-topic-invalid-attribute-creates-nothing calls sns.create_topic(Name=<name>, Attributes={"Policy": "{not json"}).
Expected (AWS, recorded): Error.Code == "InvalidParameter", Error.Message == "Invalid parameter: Policy Error: null", HTTP 400.
Actual (emulator): Error.Code == "InvalidParameter" (correct), Error.Message == "Invalid parameter: Attributes Reason: Policy Error: null".
Replay assertion: AssertionError: unexpected message for a malformed Policy at create: 'Invalid parameter: Attributes Reason: Policy Error: null'.
Source of the divergence: services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/state/topic_attributes.rs line ~450 — `Err(_) => Some(member.whole_sentence_refusal(&format!("{name} Error: null")))` — reached from services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/ops/create_topic.rs lines 360-384, which passes state::AttributeMember::Map, whose whole_sentence_refusal prepends `Invalid parameter: Attributes Reason: `.

## Steps to Reproduce
1. Call SNS CreateTopic with Name=<any valid topic name> and Attributes={"Policy": "{not json"} (any value that is not parseable JSON).
2. Observe the returned ClientError: the code is InvalidParameter with HTTP 400 as AWS returns, but the message is 'Invalid parameter: Attributes Reason: Policy Error: null' instead of AWS's 'Invalid parameter: Policy Error: null'.
3. Re-replay check sns.create-topic-invalid-attribute-creates-nothing to confirm the fix; the check then goes on to assert GetTopicAttributes on the ARN is NotFound ('Topic does not exist') and that the same name creates normally without the bad attribute.
