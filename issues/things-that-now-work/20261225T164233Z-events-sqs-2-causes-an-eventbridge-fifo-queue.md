Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.standard-and-fifo-queue-targets-receive-the-same-json-envelope events__sqs.fifo-queue-target-deduplication-id-is-the-sha256-of-the-delivered-envelope events__sqs.fifo-target-with-constant-input-delivers-repeated-events-once events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent
Issue-Key: events__sqs.standard-and-fifo-queue-targets-receive-the-same-json-envelope|run#38|AssertionError|assert attrs.get("MessageDeduplicationId") == dedup, (
Issue-Key: events__sqs.fifo-queue-target-deduplication-id-is-the-sha256-of-the-delivered-envelope|run#24|KeyError|assert attrs["MessageDeduplicationId"] == want, (
Issue-Key: events__sqs.fifo-target-with-constant-input-delivers-repeated-events-once|_receive#18|KeyError|out.append((msg["Body"], msg["Attributes"]["MessageDeduplicationId"]))
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|with ThreadPoolExecutor(max_workers=12) as pool:
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: f33968744055f439071d896a95ee5426bac11aa5

# events__sqs: 2 causes — an EventBridge FIFO queue target's messages carry no MessageDeduplicationId, and a 1,000-event custom-bus fanout to four rules never completes

> _Note: this issue was identified against the code base at commit `f33968744055f439071d896a95ee5426bac11aa5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Two net-new root causes grounded in failing behavioral checks of the events__sqs suite.

=== Cause 1 of 2: a message EventBridge delivers to a content-deduplicated FIFO queue target comes back with no MessageDeduplicationId ===
AWS: Smithy: PutTargets.Targets[].SqsParameters.MessageGroupId is the group a FIFO target is delivered under; ReceiveMessage.MessageSystemAttributeNames accepts MessageDeduplicationId and Messages[*].Attributes carries it. On a FIFO queue with ContentBasedDeduplication=true (these checks create the target queue that way), the deduplication id of a send that carries none is the SHA-256 of the delivered body — here the JSON EventBridge envelope — and that derived hash IS the message's MessageDeduplicationId, returned as lower-case hex by a ReceiveMessage that asks for it. That is also what makes a repeated event with a constant Input deliver once. Status 200; no error.
Emulator: the envelope itself and Attributes.MessageGroupId are delivered correctly, but MessageDeduplicationId is never present. `standard-and-fifo-queue-targets-receive-the-same-json-envelope`: "FIFO copy's MessageDeduplicationId was None, expected the SHA-256 of its body '9104fc1b…'". `fifo-queue-target-deduplication-id-is-the-sha256-of-the-delivered-envelope`: KeyError 'MessageDeduplicationId' on the returned Attributes map. `fifo-target-with-constant-input-delivers-repeated-events-once`: KeyError 'Attributes' — when MessageDeduplicationId is the only system attribute requested the emulator returns no Attributes map at all.
Why: a consumer of an EventBridge FIFO target uses the deduplication id to prove exactly-once handling of a repeated event (constant-Input targets, retried PutEvents, replays) and to correlate an envelope with the id that collapsed it; here it reads nothing, and SDK code indexing Attributes['MessageDeduplicationId'] raises instead of returning a value.
Fix: the SQS data plane, not the EventBridge target code: the SendMessage/enqueue path must persist the body-hash deduplication id when ContentBasedDeduplication resolves it, and the ReceiveMessage serializer must emit it under the requested system-attribute names (and still emit the Attributes map for the attributes it does have). Same root cause as the `sqs` issue filed in this sweep (sqs.content-based-dedup-hash-ignores-group-id-and-trace-header); this issue exists separately only because these checks are reported under the events__sqs service. If the EventBridge delivery path instead sets the dedup id itself rather than letting the queue derive it, it must set it to the SHA-256 of the body it sends.
Traces: events__sqs.standard-and-fifo-queue-targets-receive-the-same-json-envelope, events__sqs.fifo-queue-target-deduplication-id-is-the-sha256-of-the-delivered-envelope, events__sqs.fifo-target-with-constant-input-delivers-repeated-events-once.

=== Cause 2 of 2: a 1,000-event custom-bus fanout to four rules never completes ===
AWS: recorded behavior only — Smithy states no latency or throughput requirement for PutEvents. The recording shows a custom bus with four rules (prefix, numeric, detail-type, anything-but patterns), each with one SQS queue target, accepting 1,000 events published in 100 PutEvents batches of 10 with FailedEntryCount 0, and every matching event arriving at least once at each rule's queue so the four queues can be drained and the 50/500/1000/950 partitions verified.
Emulator: the check does not complete at all — "Check timed out after 60.0s". The only evidence is the timeout: the warm-up (which publishes until every one of the four queues has proven it can receive) plus the 1,000-event publish and drain do not finish inside the budget, where the same workload completes on AWS. Hypothesis: per-event rule evaluation or per-message enqueue in the EventBridge delivery path is linear/serialised badly enough that a 1,000-event fanout to four targets stalls; it could also be that one of the four queues never receives and the warm-up loop spins to its own deadline.
Why: a client that fans a realistic event volume out of a custom bus gets no verdict at all — delivery either stops or is so slow that no bounded consumer observes the fanout, so pattern coverage at volume cannot be relied on and any test with a realistic event count hangs instead of failing cleanly.
Fix: the EventBridge PutEvents/rule-matching and target-delivery path (and its interaction with the SQS enqueue path) — the fanout must make progress at volume; start by checking whether all four rules ever deliver at all and whether delivery is serialised per event rather than per batch.
Traces: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent.

## Evidence
Cause 1:
- events__sqs.standard-and-fifo-queue-targets-receive-the-same-json-envelope [mismatch]: AssertionError "FIFO copy's MessageDeduplicationId was None, expected the SHA-256 of its body '9104fc1bb6afa987c0310048cd41912a643213b2dc0d37d5b5d37230efb47063'" (that digest is this run's sample value; the requirement is SHA-256 of the delivered body, lower-case hex). The envelope keys and the standard-queue copy matched.
- events__sqs.fifo-queue-target-deduplication-id-is-the-sha256-of-the-delivered-envelope [error]: ReceiveMessage with MessageSystemAttributeNames=['MessageDeduplicationId','MessageGroupId'] returned Attributes with MessageGroupId == 'ledger-7' (correct) but no MessageDeduplicationId -> KeyError: 'MessageDeduplicationId'.
- events__sqs.fifo-target-with-constant-input-delivers-repeated-events-once [error]: ReceiveMessage with MessageSystemAttributeNames=['MessageDeduplicationId'] returned messages with no 'Attributes' member -> KeyError: 'Attributes'.
All three target queues were created with Attributes {'FifoQueue':'true','ContentBasedDeduplication':'true'} and the targets carried SqsParameters.MessageGroupId, so the expected id is the queue's own content hash.

Cause 2:
- events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent [mismatch]: "Check timed out after 60.0s". The check creates a custom bus, four rules (source+detail.tenant prefix / detail.n numeric >= 500 / detail-type / detail.tenant anything-but) each with one SQS queue target and an events.amazonaws.com SendMessage policy, warms up until all four queues have received, publishes 1,000 events in batches of 10 asserting FailedEntryCount 0 per batch, then drains the four queues expecting the 50/500/1000/950 partitions. No assertion was reached.

## Steps to Reproduce
Cause 1: create an event bus and a rule matching a source; create a FIFO queue with Attributes {'FifoQueue':'true','ContentBasedDeduplication':'true'} and a policy allowing events.amazonaws.com to sqs:SendMessage; put_targets with the queue ARN and SqsParameters={'MessageGroupId':'<group>'}; put_events one matching event; receive_message with MessageSystemAttributeNames=['MessageDeduplicationId','MessageGroupId'] — AWS returns Attributes.MessageDeduplicationId equal to the lower-case hex SHA-256 of the delivered body, the emulator returns no such attribute (and no Attributes map when it is the only one requested). Repeat with a target carrying a constant Input and publish the same event twice: AWS delivers it once under that one hash.

Cause 2: create a custom event bus; create four rules on it with the patterns {source, detail.tenant prefix 't-000'}, {source, detail.n numeric >= 500}, {source, detail-type}, {source, detail.tenant anything-but 't-000'}, each with its own SQS queue target and an events.amazonaws.com SendMessage policy; publish 1,000 events (tenant cycling over 20 values, n = index) in PutEvents batches of 10; drain the four queues concurrently. AWS delivers 50/500/1000/950 events respectively, at least once each; against the emulator the run does not complete.

## Resolution

Cause 1 is FIXED; cause 2 is DECLINED as a per-run wall-clock measurement (below).

Cause 1 — a FIFO message was recorded under the `MessageDeduplicationId` the REQUEST supplied,
and a token the queue derived from the body under `ContentBasedDeduplication` was kept only as
the key the send was deduplicated under, so it was stored nowhere and a receive had nothing to
report (and omitted the whole `Attributes` map when it was the only attribute selected). A
message is now held under the token its send RESOLVED — the producer's own value, or the
lower-case hex SHA-256 of the body where the producer named none and the queue derives one —
which is the identity the send was admitted under and so what a receive reports under that name,
through `SendMessage` and `SendMessageBatch` alike, and through every service that delivers into
a queue by making those calls (an EventBridge FIFO target sends no deduplication id precisely so
that the queue derives it). Pinned by
`services/service-com-amazonaws-sqs-amazonsqs/tests/all/reported_deduplication_id.rs` and, end to
end from a rule's FIFO target, by
`services/service-com-amazonaws-eventbridge-awsevents/tests/all/fifo_queue_target_delivery.rs`.

Cause 2 — DECLINED. Nothing the emulator answers in this scenario diverges: the fan-out is
served, completely and promptly. Measured against the emulator a client STARTS — the built
binary over its TLS port, twelve publishing clients and three drain workers per queue, the
recorded check's own shape (a warm-up barrier per queue, 1,000 events in 100 batches of ten, then
long-polling drains that stop on each rule's expected count) — the warm-up confirms all four
queues in ONE round and the whole exchange finishes in 7.5 s, each queue handing over exactly the
50/500/1000/950 messages its own pattern selects with no empty poll spent waiting for a delivery
that never came. The behaviour is pinned by
`services/service-com-amazonaws-eventbridge-awsevents/tests/all/bulk_fan_out.rs` (the same
thousand-event partition in process) and
`core/router/tests/all/events_bulk_fan_out_onto_a_holding_queue.rs` (the same partition on the
started emulator, twelve clients at a time). What is left is the replayed client's own elapsed
time against the harness's 60 s cap — a per-run measurement of the host the replay ran on, and of
a client this emulator cannot make faster — against a requirement no response carries: as this
report states, "Smithy states no latency or throughput requirement for PutEvents". The same check
has been reported against that measurement before (20261111T221227Z, 20261116T101400Z,
20261125T162859Z, 20261204T181635Z, 20261206T152830Z, 20261206T170621Z, 20261212T025642Z,
20261216T202848Z).
