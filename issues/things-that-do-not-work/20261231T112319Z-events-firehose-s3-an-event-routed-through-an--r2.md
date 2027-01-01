Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__firehose__s3.eventbridge-put-events-triggers-firehose-to-s3
Issue-Key: events__firehose__s3.eventbridge-put-events-triggers-firehose-to-s3|_warm_up_delivery#9|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# events__firehose__s3: an event routed through an EventBridge rule's Firehose target is not readable in the destination bucket until a whole BufferingHints interval has elapsed, so a producer polling for its own record never sees it

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: an event delivered by an EventBridge rule to a Firehose target reaches the stream (older events do appear in the destination bucket), but the record is held for the destination's whole BufferingHints$IntervalInSeconds before any object carrying it is readable. A producer that puts an event and then polls the destination bucket for that specific event for 20 s never finds it, while events put one or two attempts earlier are already there — so the scenario's bounded warm-up (resend a throwaway event, poll 20 s for it, up to 180 s total) never confirms the wiring and the whole EventBridge -> Firehose -> S3 scenario reaches no verdict. Failing check id for this cause: events__firehose__s3.eventbridge-put-events-triggers-firehose-to-s3.

AWS: recorded behavior only for the latency — the Smithy model fixes no delivery span. What the model DOES state is that the buffering parameters are hints, not waits: BufferingHints — 'These options are treated as hints, and therefore Firehose might choose to use different values when it is optimal' — and CreateDeliveryStream — 'BufferingHints is a hint, so there are some cases where the service cannot adhere to these conditions strictly.' The recording this check replays shows an event put through PutEvents becoming readable in the destination bucket inside the 20 s window that follows that put, with the stream configured BufferingHints SizeInMBs 1 / IntervalInSeconds 60; the scenario's 180 s budget is sized for a handful of such attempts, so a per-attempt latency at or beyond 20 s is not a behaviour the recording admits.

Emulator: the delivery clock charges each record the destination's configured interval in full. services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery.rs states the rule it implements — 'the interval a destination asks for is the whole wait its records get, to the second' — so with IntervalInSeconds=60 nothing a producer writes becomes readable for up to a minute, and a client polling 20 s for its own record sees only the records of earlier buffers. The replay observed exactly that: the bucket held the warm-up events of the earlier attempts (markers warmup-..., 20 s apart, ids ...0001 onwards) and never the marker of the attempt currently being polled, for all nine attempts inside 180 s.

Why: a client that writes through Firehose and then reads the destination back to confirm the write — the normal way an event-driven pipeline is smoke-tested, and what this scenario does — concludes the pipeline is broken, because its own record is absent for longer than any bounded wait it makes. Nothing downstream of the warm-up in this scenario is reachable: the batched PutEvents fan-out (one distinct record per event, Detail marker/index preserved, Source echoed) and Firehose's default YYYY/MM/DD/HH key layout are never asserted at all.

Fix: the delivery clock of the Firehose destination — services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery.rs (delivery_window / due_at and the cadence they derive from BufferingHints, FULL_BUFFER_DELIVERY_SPAN at line 269). Treat the configured interval as the hint the model says it is: a small buffer must become readable to the producer well inside that interval rather than being charged the full span, so a producer's own bounded read-back of a record it just wrote succeeds. Hypothesis, not stated by the model or the recording: the observed latency equals the full configured 60 s interval, which is why every 20 s read-back window misses its own marker.

Traces: events__firehose__s3.eventbridge-put-events-triggers-firehose-to-s3. Bucket, stream, rule and marker names and the event ids/timestamps in the replay output are per-run values and are not part of the requirement. Note for the fixer: the open issue 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md concerns CloudFormation deploys in this service and does not cover this; the delivery-latency failure of the nine-stack estate is filed separately as 20261220T212033Z-cloudformation-docdb-dynamodb-ecs-elbv2-firehose-lambda-rds-4f1068.md.

## Evidence
Expected (AWS, per the recording): after PutEvents on a source matched by an ENABLED rule whose target is an ACTIVE DirectPut delivery stream with BufferingHints SizeInMBs 1 / IntervalInSeconds 60, an object carrying that event's Detail is readable in the destination bucket within the 20 s the producer polls for it, under a key matching ^\\d{4}/\\d{2}/\\d{2}/\\d{2}/.

Actual (emulator, HTTP 200 throughout; no error code or message diverges): the event is never readable inside the 20 s window after its own PutEvents, for nine consecutive attempts across 180 s, although events from earlier attempts are present in the bucket. Replay assertion: AssertionError: warmup event never delivered to S3 via Firehose within 180.0s. Last result: [{'version': '0', 'id': '...0001', 'detail-type': 'sim2real.test.warmup', 'source': '<source>', 'time': '...:46:13Z', 'detail': {'marker': 'warmup-<a>'}}, {... '...0002' ...:46:33Z ... 'warmup-<b>'}, {... '...0003' ...:46:53Z ...}, {... '...0004' ...:47:13Z ...}, {... '...0005' ...:47:33Z ...}, {... '...0006' ...}] — i.e. the records lag the puts by roughly one buffering interval, which is also what the emulator's own delivery module documents ('the interval a destination asks for is the whole wait its records get, to the second', services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery.rs). Event ids and times shown are per-run values.

## Steps to Reproduce
1. Create an S3 bucket, an IAM role trusting firehose.amazonaws.com that may write to it, and an IAM role trusting events.amazonaws.com allowed firehose:PutRecord/PutRecordBatch.
2. CreateDeliveryStream (DeliveryStreamType=DirectPut) with S3DestinationConfiguration naming that bucket/role and BufferingHints {SizeInMBs: 1, IntervalInSeconds: 60}; wait for ACTIVE.
3. PutRule with EventPattern {"source": ["<source>"]} State=ENABLED, and PutTargets with the delivery stream ARN plus the events role ARN (FailedEntryCount must be 0).
4. PutEvents one entry with that Source and a Detail carrying a unique marker.
5. For the next 20 s, list the bucket and read every object, parsing the concatenated JSON: the marker just put is absent for the whole window (markers from earlier puts are present). AWS makes the just-put event readable inside this window.
6. Re-replay events__firehose__s3.eventbridge-put-events-triggers-firehose-to-s3 to confirm the fix; the assertions after the warm-up (three batched markers delivered as distinct records with their index/source preserved, under a YYYY/MM/DD/HH/ key) are behind this gate and should be checked for residual divergence once it passes.
