Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sqs.deploy-content-based-deduplication-delivers-a-repeated-body-once
Issue-Key: cloudformation__sqs.deploy-content-based-deduplication-delivers-a-repeated-body-once|run#22|AssertionError|assert delivered == want, f"the queue delivered {delivered!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sqs#AmazonSQS
Issue-Commit: f33968744055f439071d896a95ee5426bac11aa5

# cloudformation__sqs: a CloudFormation-deployed ContentBasedDeduplication FIFO queue delivers its messages with no MessageDeduplicationId

> _Note: this issue was identified against the code base at commit `f33968744055f439071d896a95ee5426bac11aa5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Cause 1 of 1: on a FIFO queue deployed from a template with ContentBasedDeduplication, the deduplication id SQS derives from the body is not stored, so ReceiveMessage returns those messages with no MessageDeduplicationId — while a message sent with an explicit id is returned with its id intact.

AWS: Smithy: ReceiveMessage.MessageSystemAttributeNames accepts MessageDeduplicationId and Messages[*].Attributes carries it; AWS::SQS::Queue exposes ContentBasedDeduplication as a plain queue attribute, so a CloudFormation-created queue behaves identically to one created through CreateQueue. Per the Developer Guide ("FIFO queues — exactly-once processing"), a send with no MessageDeduplicationId on such a queue is deduplicated under the SHA-256 of its body and that derived hash IS the message's MessageDeduplicationId, returned (lower-case hex) by a later ReceiveMessage that asks for it; an explicit MessageDeduplicationId replaces the hash and is returned verbatim. Status 200; no error involved.

Emulator: the stack deploys CREATE_COMPLETE, the physical id is the queue URL, the duplicate body is correctly delivered only once and in the right order, but the two content-deduplicated messages come back with an empty/absent MessageDeduplicationId while the third, sent with an explicit id, comes back with it. Replay: the queue delivered [(first body, ''), (second body, ''), (first body, 'replay-1')] where AWS delivers [(first body, SHA-256(first body)), (second body, SHA-256(second body)), (first body, 'replay-1')].

Why: a client that reads MessageDeduplicationId off a deployed FIFO queue to prove which id collapsed a duplicate — idempotency ledgers, replay/audit tooling, and the deployment tests that assert a template's ContentBasedDeduplication actually took effect — observes an empty value and cannot distinguish a content-deduplicated message from one with no id at all.

Fix: this is the SQS data plane, not the CloudFormation resource handler: the SendMessage/SendMessageBatch path and the SQS message state must persist the body-hash deduplication id when ContentBasedDeduplication resolves it, and the ReceiveMessage serializer must emit it under the requested system-attribute names. Same root cause as the `sqs` issue filed in this sweep (causes listed under sqs.content-based-dedup-hash-ignores-group-id-and-trace-header); fixing it there closes this check too, and this issue exists only because the check is reported under the cloudformation__sqs service.

Traces: cloudformation__sqs.deploy-content-based-deduplication-delivers-a-repeated-body-once.

## Evidence
Check cloudformation__sqs.deploy-content-based-deduplication-delivers-a-repeated-body-once, ReceiveMessage with MessageSystemAttributeNames=['MessageDeduplicationId'], HTTP 200 on both sides.

Expected (AWS): [('{"entry": "debit", "amount": 17}', '1cebe4e345b795b8bbd92c02d16b66662e3aeedcd3ebb1fafed5fa2c7e8be0b2'), ('{"entry": "credit", "amount": 17}', 'a4ab093c52443ae9900d384361f75274459c88b8a54a97e7634a24ef613a155f'), ('{"entry": "debit", "amount": 17}', 'replay-1')] — the first two ids are the lower-case hex SHA-256 of their own bodies (this run's sample values; the requirement is "the SHA-256 of the body"), the third is the explicit id from the request.

Actual (emulator): [('{"entry": "debit", "amount": 17}', ''), ('{"entry": "credit", "amount": 17}', ''), ('{"entry": "debit", "amount": 17}', 'replay-1')] — no MessageDeduplicationId attribute for the two content-deduplicated messages, the explicit id present.

Everything else in the check passed: CREATE_COMPLETE, PhysicalResourceId == queue URL, the repeated body delivered exactly once, delivery order, and the trailing long poll returning empty.

## Steps to Reproduce
1. create_stack with a template containing one AWS::SQS::Queue whose Properties set QueueName '<name>.fifo', FifoQueue true and ContentBasedDeduplication true; wait for CREATE_COMPLETE.
2. get_queue_url for that name.
3. send_message(MessageBody=A, MessageGroupId='book') twice, then send_message(MessageBody=B, MessageGroupId='book'), then send_message(MessageBody=A, MessageGroupId='book', MessageDeduplicationId='replay-1').
4. receive_message(MaxNumberOfMessages=10, MessageSystemAttributeNames=['MessageDeduplicationId']) until three messages are drained, recording (Body, Attributes.MessageDeduplicationId).
5. AWS yields (A, sha256(A)), (B, sha256(B)), (A, 'replay-1'). The emulator yields (A, absent), (B, absent), (A, 'replay-1').
