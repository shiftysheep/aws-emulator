Issue-Source: trace-sweep-divergence
Issue-Trace: create-pipe-ecs-placement-strategy-field-length-bounds
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-pipe-ecs-placement-strategy-field-length-bounds pipes-create-pipe-batch-depends-on-count-bound pipes-create-pipe-ecs-ephemeral-storage-limit pipes-create-pipe-ecs-task-definition-arn-length-bound pipes-ecs-target-capacity-provider-name-length-bound pipes-ecs-target-placement-expression-length-bound pipes-ecs-target-placement-strategy-count-bound
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.SqsQueueParameters.BatchSize
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 2f3f719ed99e11fba59e3024b05397c4d98a5d72

# pipes: DescribePipe reports a hardcoded SQS source BatchSize instead of the value CreatePipe was given

> _Note: this issue was identified against the code base at commit `2f3f719ed99e11fba59e3024b05397c4d98a5d72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePipe

## Description
Cause 1 of 1: DescribePipe does not round-trip SourceParameters.SqsQueueParameters.BatchSize as it was supplied to CreatePipe.

AWS: Smithy (com.amazonaws.pipes) — PipeSourceSqsQueueParameters.BatchSize targets LimitMax10000, an integer with @range min 1 / max 10000, documented as "The maximum number of records to include in each batch." The member carries NO @default trait, so the service stores whatever the caller supplied on CreatePipe/UpdatePipe and DescribePipe returns that stored value verbatim. In the recordings, CreatePipe is called with SourceParameters.SqsQueueParameters.BatchSize = 1 and the recorded DescribePipe response (HTTP 200) reports $.SourceParameters.SqsQueueParameters.BatchSize = 1 — the value the pipe was configured with.

Emulator: DescribePipe answers HTTP 200 (status matches) but the body reports $.SourceParameters.SqsQueueParameters.BatchSize = 10 for a pipe created with BatchSize = 1. The value is independent of the request, i.e. a fixed fallback (10, the Lambda event-source-mapping style default) is being written into or serialized for the SQS source parameters rather than the caller's value being persisted and echoed. The divergence reproduces across 8 steps in 7 distinct fixtures, every one of them a pipe whose SQS source was created with BatchSize = 1.

Why: a client that configures the source batch size and then reads the pipe back — a console refresh, a CloudFormation/Terraform drift read, or any create-then-describe assertion — sees a batch size it never requested. Infrastructure tools treat the describe result as the authoritative current state, so they either report permanent spurious drift or try to "correct" the configuration on every apply. Any consumer sizing its downstream batch handling from DescribePipe sizes it for 10 records when the pipe was built for 1.

Fix: the pipes CreatePipe handler's persistence of SourceParameters (the SqsQueueParameters branch) and/or the DescribePipe response serializer that projects stored source parameters back out — the supplied BatchSize must be stored and returned unchanged, and no value may be substituted for a member the model gives no @default. The same round-trip must hold for UpdatePipe.

Traces: create-pipe-ecs-placement-strategy-field-length-bounds#task#10 (representative); also pipes-create-pipe-batch-depends-on-count-bound#task#5, pipes-create-pipe-ecs-ephemeral-storage-limit#task#9, pipes-create-pipe-ecs-task-definition-arn-length-bound#task#6, pipes-ecs-target-capacity-provider-name-length-bound#task#11, pipes-ecs-target-placement-expression-length-bound#task#7, pipes-ecs-target-placement-strategy-count-bound#task#11. No open pipes issue covers this: the nearest ones concern UpdatePipe merge semantics for SourceParameters (20261226T021912Z-pipes-updatepipe-merges-an-amazon-web-services-service.md) and FilterCriteria re-installation (20261103T175414Z), neither of which is about CreatePipe's stored BatchSize being replaced by a constant on describe.

## Evidence
Divergence cluster service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.SqsQueueParameters.BatchSize
verdict: mismatch, expected_status 200, actual_status 200
detail: "$.SourceParameters.SqsQueueParameters.BatchSize: value_mismatch (expected 1, got 10)"

Expected (recorded AWS DescribePipe body): SourceParameters.SqsQueueParameters.BatchSize = 1 — the value passed to CreatePipe.
Actual (emulator DescribePipe body): SourceParameters.SqsQueueParameters.BatchSize = 10 — a constant unrelated to the request.

Representative: fixture create-pipe-ecs-placement-strategy-field-length-bounds, step task#10.
affected_count 7 (8 steps total), all in the pipes service, all pipes whose SQS source was created with BatchSize = 1.
Model reference: PipeSourceSqsQueueParameters.BatchSize -> LimitMax10000 (integer, @range 1..10000, no @default).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture create-pipe-ecs-placement-strategy-field-length-bounds and stop at step task#10. The fixture earlier calls CreatePipe with SourceParameters.SqsQueueParameters.BatchSize = 1.
3. Equivalently by hand: CreatePipe with an SQS source and SourceParameters={"SqsQueueParameters":{"BatchSize":1}}, then call DescribePipe for that pipe name.
4. Observe the HTTP 200 response body: $.SourceParameters.SqsQueueParameters.BatchSize is 10, while the recorded AWS response for the same request is 1.
5. Repeat with any other in-range BatchSize (e.g. 5, 7000) to confirm the reported value does not track the request.
6. The same mismatch reproduces at pipes-create-pipe-batch-depends-on-count-bound#task#5, pipes-create-pipe-ecs-ephemeral-storage-limit#task#9, pipes-create-pipe-ecs-task-definition-arn-length-bound#task#6, pipes-ecs-target-capacity-provider-name-length-bound#task#11, pipes-ecs-target-placement-expression-length-bound#task#7 and pipes-ecs-target-placement-strategy-count-bound#task#11.
