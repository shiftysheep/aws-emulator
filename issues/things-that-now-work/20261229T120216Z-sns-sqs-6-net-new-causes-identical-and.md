Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs.content-based-deduplication-on-a-standard-topic-rejected-and-its-identical-bodies-both-delivered sns__sqs.content-deduplicating-fifo-queue-keeps-identical-bodies-its-fifo-topic-sent-under-distinct-ids sns__sqs.anything-but-attribute-policy-admits-an-unlisted-array-member-but-no-string-holding-array-text sns__sqs.equals-ignore-case-with-a-numeric-operand-is-refused-and-its-string-form-delivers sns__sqs.or-branch-holding-a-nested-object-is-refused-for-attributes-and-delivers-under-body-scope sns__sqs.fifo-topic-false-creates-a-standard-topic-that-delivers-ungrouped-publishes
Issue-Key: sns__sqs.content-based-deduplication-on-a-standard-topic-rejected-and-its-identical-bodies-both-delivered|run#48|AssertionError|assert sent <= set(delivered), (
Issue-Key: sns__sqs.content-deduplicating-fifo-queue-keeps-identical-bodies-its-fifo-topic-sent-under-distinct-ids|_drain_until#30|AssertionError|raise AssertionError(
Issue-Key: sns__sqs.anything-but-attribute-policy-admits-an-unlisted-array-member-but-no-string-holding-array-text|run#35|AssertionError|assert seen == admitted, (
Issue-Key: sns__sqs.equals-ignore-case-with-a-numeric-operand-is-refused-and-its-string-form-delivers|run#13|AssertionError|assert (code, message) == ("InvalidParameter", expected), (
Issue-Key: sns__sqs.or-branch-holding-a-nested-object-is-refused-for-attributes-and-delivers-under-body-scope|_refused#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: sns__sqs.fifo-topic-false-creates-a-standard-topic-that-delivers-ungrouped-publishes|run#8|AssertionError|assert attrs.get("FifoTopic") is None, (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# sns__sqs: 6 net-new causes — identical and FIFO publishes never reach the subscribed queue, anything-but admits array-looking strings, a nested $or branch is accepted, and FifoTopic 'false' is reported

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Six net-new causes in the SNS-to-SQS surface.

Cause 1 of 6: two identical publishes to a STANDARD topic reach the subscribed queue not at all.
AWS: a standard topic does not deduplicate: publishing the same Message body twice returns two distinct MessageIds and BOTH notifications are delivered to the subscribed queue, each envelope carrying the published body (recorded behavior only; reference cited in the check: the CreateTopic API reference).
Emulator: both publishes return distinct MessageIds, but neither notification arrives — the check drains the queue for its full budget and reports "2 of 2 never arrived".
Why: messages are lost silently. A publisher is told its message was accepted (MessageId returned) and the subscriber never receives it; any workload that republishes identical payloads loses all of them.
Fix: the standard-topic fan-out path for repeated identical bodies (a body-keyed suppression in the publish/delivery path has no place on a standard topic).
Traces: sns__sqs.content-based-deduplication-on-a-standard-topic-rejected-and-its-identical-bodies-both-delivered.

Cause 2 of 6: a FIFO topic delivers nothing to its subscribed FIFO queue.
AWS: SNS hands a FIFO queue the deduplication id of each publish; a content-deduplicating FIFO QUEUE therefore keeps two identical raw bodies the topic sent under distinct MessageDeduplicationIds, while a content-based topic hashes the body (SHA-256) into the id so one copy is dropped. Each group's messages arrive in order, with MessageGroupId and MessageDeduplicationId as system attributes (reference cited in the check: the SNS FIFO message-deduplication guide).
Emulator: NOTHING arrives — not even the distinct-bodied sentinels ('explicit-end', 'hashed-end') — so the whole FIFO topic to FIFO queue path is dead.
Why: FIFO fan-out is unusable; a subscriber receives no messages at all while publishes report success.
Fix: the FIFO topic's SQS delivery path (and the deduplication-id/group-id propagation it must carry onto SendMessage).
Traces: sns__sqs.content-deduplicating-fifo-queue-keeps-identical-bodies-its-fifo-topic-sent-under-distinct-ids.

Cause 3 of 6: `anything-but` admits a String attribute whose text is a JSON array.
AWS: {"sport": [{"anything-but": ["rugby"]}]} on attributes admits a String 'hockey' and a String.Array holding an unlisted member, and WITHHOLDS 'rugby', a rugby-only array and every String whose text happens to look like a JSON array (reference cited in the check: the SNS string-value-matching guide).
Emulator: the array-looking Strings are delivered — 'string-holding-array-text', 'string-holding-mixed-array-text' and 'string-holding-unlisted-array-text' all arrived alongside the two admitted probes.
Why: a negative filter admits messages a subscriber excluded, and the set depends on whether a String's text parses as JSON — behavior a client cannot predict.
Fix: the filter-policy evaluator's typing of attribute values — a String attribute is one opaque value, never re-parsed as an array, for anything-but matching.
Traces: sns__sqs.anything-but-attribute-policy-admits-an-unlisted-array-member-but-no-string-holding-array-text.

Cause 4 of 6: the equals-ignore-case non-string-operand refusal message is re-worded.
AWS: Subscribe with FilterPolicy {"tier":[{"equals-ignore-case":7}]} is refused InvalidParameter with `Invalid parameter: Attributes Reason: FilterPolicy: equals-ignore-case match pattern must be a string\n at [Source: (String)"<the policy text as submitted>"; line: 1, column: <column just past the operand>]` — the fixed text is `FilterPolicy: equals-ignore-case match pattern must be a string` plus the parser's `\n at [Source: (String)"..."; line: 1, column: N]` frame, whose quoted source and column come from the request.
Emulator: same code and frame but the sentence reads `equals-ignore-case takes a string`.
Why: the message is a requirement; a client matching SNS's validation text never matches this one.
Fix: the message string in the filter-policy operator validation.
Traces: sns__sqs.equals-ignore-case-with-a-numeric-operand-is-refused-and-its-string-form-delivers.

Cause 5 of 6: an attribute-scoped `$or` branch holding a nested object is accepted.
AWS: Subscribe is refused InvalidParameter with `Invalid parameter: Attributes Reason: Filter policy scope MessageAttributes does not support nested filter policy` (all fixed text) when an attribute-scoped policy's `$or` branch descends into an object (e.g. {"kind":["order"],"$or":[{"tier":["gold"]},{"ship":{"mode":["rush"]}}]}), and no subscription is created; the same policy under FilterPolicyScope MessageBody is accepted (references cited in the check: the and-or-logic and filter-policy-constraints guides).
Emulator: the subscribe succeeds and returns a SubscriptionArn.
Why: a subscription AWS refuses is created with a policy the attribute scope cannot evaluate, so the subscriber's filtering silently differs from what it declared.
Fix: the filter-policy scope validation in Subscribe/SetSubscriptionAttributes — reject nesting under MessageAttributes scope.
Traces: sns__sqs.or-branch-holding-a-nested-object-is-refused-for-attributes-and-delivers-under-body-scope.

Cause 6 of 6: GetTopicAttributes reports FifoTopic 'false' on a standard topic.
AWS: FifoTopic appears only on FIFO topics; a topic created with Attributes {'FifoTopic': 'false'} is a standard topic whose Attributes map has NO FifoTopic key.
Emulator: the key is present with the value 'false'.
Why: clients test the attribute's presence to decide whether MessageGroupId/MessageDeduplicationId are required; a materialised 'false' breaks that test.
Fix: the topic-attribute projection in GetTopicAttributes.
Traces: sns__sqs.fifo-topic-false-creates-a-standard-topic-that-delivers-ungrouped-publishes.

## Evidence
Cause 1: "a standard topic does not deduplicate: both identical publishes must reach the queue; 2 of 2 never arrived".
Cause 2: "sentinels ['explicit-end', 'hashed-end'] not all delivered in time; got []".
Cause 3: "anything-but [rugby] delivered ['array-with-unlisted', 'string-holding-array-text', 'string-holding-mixed-array-text', 'string-holding-unlisted-array-text', 'string-unlisted']; expected exactly ['array-with-unlisted', 'string-unlisted']".
Cause 4: got 'Invalid parameter: Attributes Reason: FilterPolicy: tier: equals-ignore-case takes a string\n at [Source: (String)"{"tier":[{"equals-ignore-case":7}]}"; line: 1, column: 33]'; expected '...FilterPolicy: equals-ignore-case match pattern must be a string\n at [Source: (String)"<policy>"; line: 1, column: <N>]'.
Cause 5: Subscribe returned {'SubscriptionArn': 'arn:aws:sns:<region>:<account>:<topic>:<uuid>', 'HTTPStatusCode': 200}; expected ('InvalidParameter', 'Invalid parameter: Attributes Reason: Filter policy scope MessageAttributes does not support nested filter policy').
Cause 6: "a standard topic reported FifoTopic='false'; expected the attribute absent".

## Steps to Reproduce
Cause 1: create a standard topic with an SQS subscriber, publish the SAME Message body twice, and poll the queue — both notifications must arrive.
Cause 2: create two FIFO topics (ContentBasedDeduplication false and true), subscribe both to one content-deduplicating FIFO queue with RawMessageDelivery, publish two identical bodies plus a sentinel per topic, and drain the queue.
Cause 3: subscribe with FilterPolicy {"sport": [{"anything-but": ["rugby"]}]} and publish a String attribute whose StringValue is '["hockey"]' — it must be withheld.
Cause 4: subscribe with FilterPolicy '{"tier":[{"equals-ignore-case":7}]}' and read Error.Message.
Cause 5: subscribe with FilterPolicy {"kind":["order"],"$or":[{"tier":["gold"]},{"ship":{"mode":["rush"]}}]} and no FilterPolicyScope — expect InvalidParameter and no subscription.
Cause 6: create_topic(Name=<name>, Attributes={'FifoTopic':'false'}) then GetTopicAttributes — no FifoTopic key.
