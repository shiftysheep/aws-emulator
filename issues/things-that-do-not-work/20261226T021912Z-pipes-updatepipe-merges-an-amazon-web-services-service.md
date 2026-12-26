Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it|run#30|AssertionError|assert "MaximumRetryAttempts" not in reset, (
Issue-Key: pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept|run#18|AssertionError|assert sqs_after == {"BatchSize": 4}, (
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 6e7fa626ab3412265c0a72d84e8096ee4def7b51

# pipes: UpdatePipe merges an Amazon-Web-Services-service-specific SourceParameters object instead of overriding it atomically, so omitted members survive the update

> _Note: this issue was identified against the code base at commit `6e7fa626ab3412265c0a72d84e8096ee4def7b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
This issue has 1 root cause, observed on two different source-parameter objects (KinesisStreamParameters and SqsQueueParameters); both failing checks must pass before submitting.

Cause 1 of 1: UpdatePipe merges the service-specific object it is given inside SourceParameters into the stored object, keeping the members the request omitted, instead of replacing that object whole and resetting the omitted optional members to their system defaults. Failing checks: pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it and pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#UpdatePipe. Its own documentation states the rule verbatim: "When you call UpdatePipe, EventBridge only the updates fields you have specified in the request; the rest remain unchanged. The exception to this is if you modify any Amazon Web Services-service specific fields in the SourceParameters, EnrichmentParameters, or TargetParameters objects. ... EventBridge updates the fields in these objects atomically as one and overrides existing values. This is by design, and means that if you don't specify an optional field in one of these Parameters objects, EventBridge sets that field to its system-default value during the update." So an UpdatePipe carrying SourceParameters.KinesisStreamParameters={BatchSize:N} replaces the whole KinesisStreamParameters object: a previously stored MaximumRetryAttempts (UpdatePipeSourceKinesisStreamParameters.MaximumRetryAttempts, @range -1..10000, documented default -1 = infinite, reported by DescribePipe only when explicitly set) goes back to its default and DescribePipe no longer lists it, while StartingPosition — required on PipeSourceKinesisStreamParameters and not settable through the update shape — stays. Likewise SourceParameters.SqsQueueParameters={BatchSize:4} replaces UpdatePipeSourceSqsQueueParameters whole, so an earlier MaximumBatchingWindowInSeconds (@range 0..300) is dropped. The exception is scoped to the service-specific objects only: FilterCriteria and top-level fields such as Description, absent from the request, are unchanged, and an update naming only a top-level field must leave the source object exactly as it was.

Emulator: the omitted members survive. Replay: after a pipe is created with KinesisStreamParameters {StartingPosition: LATEST, BatchSize: 5}, raised to MaximumRetryAttempts 3, and then updated with SourceParameters={KinesisStreamParameters:{BatchSize:7}}, DescribePipe reports {'BatchSize': 7, 'MaximumRetryAttempts': 3, 'StartingPosition': 'LATEST'} — the bound of 3 is still there. The same on the SQS side: a pipe created with SqsQueueParameters {BatchSize: 6, MaximumBatchingWindowInSeconds: 25} and then updated with SourceParameters={SqsQueueParameters:{BatchSize:4}} reads back {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 25} instead of {'BatchSize': 4}. Both calls return 200 and the named member is applied; only the override-the-whole-object half is missing. (Member names, the values 3/7/25/4/6 and the LATEST starting position are the examples the checks used; the requirement is that any optional member absent from the object in the request is reset.)

Why: a client's only way to clear an optional source bound — a retry limit, a record-age limit, a batching window — is to send the object without it, because the API has no explicit "unset". Against this emulator the clear silently does nothing: DescribePipe keeps reporting the old bound, an infrastructure tool that round-trips the object believes it has removed a limit that is still in force, and drift detection on a template that dropped the member never converges. In the other direction a client that relies on merge semantics on real AWS loses settings it did not mean to lose, so the emulator trains the wrong model of the operation.

Fix: the UpdatePipe handler's source-parameter merge — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs (the function that builds the replacement PipeSourceParameters): when the request carries a service-specific object inside SourceParameters, the stored object must be rebuilt from that request object alone — every optional member absent from it reset to its system default and so omitted from DescribePipe, with only the members the update shape cannot carry (KinesisStreamParameters.StartingPosition / StartingPositionTimestamp) preserved — rather than field-wise merged onto the existing object. Sibling objects inside SourceParameters (FilterCriteria) and top-level fields (Description) keep today's "unspecified means unchanged" behavior, and an update that names no source object at all must leave the source object untouched.

Traces: pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it, pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept. Related open issue, named because a reader will find it and it does NOT cover this: 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md is about a RUNNING pipe's poller not picking up a replaced FilterCriteria; this one is the control-plane representation of the stored object and is observed on a STOPPED pipe with no data plane involved.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): 229/243 passed; the pipes service passed 124/130, so the control plane was serving (CreatePipe, UpdatePipe, DescribePipe, DeletePipe, plus SQS/Kinesis/IAM/STS all answered in these checks).

[mismatch] pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it
  AssertionError: an update omitting MaximumRetryAttempts should drop the bound of 3 back to the default; got {'BatchSize': 7, 'MaximumRetryAttempts': 3, 'StartingPosition': 'LATEST'}
  Expected: DescribePipe().SourceParameters.KinesisStreamParameters == {'BatchSize': 7, 'StartingPosition': 'LATEST'} (no MaximumRetryAttempts member at all).
  Actual: the MaximumRetryAttempts the previous update installed is still reported.

[mismatch] pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept
  AssertionError: after an update naming only BatchSize 4, SqsQueueParameters read back as {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 25}; the batching window of 25 should not survive
  Expected: DescribePipe().SourceParameters.SqsQueueParameters == {'BatchSize': 4}, with SourceParameters.FilterCriteria and the pipe's Description (neither named in the update) unchanged.
  Actual: the batching window set at CreatePipe survives the replacement of the object.

No error is returned in either case — UpdatePipe answers 200 and DescribePipe settles the pipe back to STOPPED; the divergence is purely which members the stored object retains. Generated pipe/queue/stream/role names, ARNs, request ids and timestamps differ every run and are examples only.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite); both checks above fail.
2. SQS leg, by hand: create two SQS queues and a role trusting pipes.amazonaws.com (sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source, sqs:SendMessage on the target). CreatePipe(Name, RoleArn, Source=<src arn>, Target=<tgt arn>, DesiredState='STOPPED', Description='orders feed with a batching window', SourceParameters={'SqsQueueParameters': {'BatchSize': 6, 'MaximumBatchingWindowInSeconds': 25}, 'FilterCriteria': {'Filters': [{'Pattern': '{"body": {"kind": ["order"]}}'}]}}).
3. Poll DescribePipe until CurrentState=='STOPPED' and confirm SqsQueueParameters == {'BatchSize': 6, 'MaximumBatchingWindowInSeconds': 25}.
4. UpdatePipe(Name, RoleArn, SourceParameters={'SqsQueueParameters': {'BatchSize': 4}}); poll DescribePipe back to STOPPED. SqsQueueParameters must read {'BatchSize': 4} with NO MaximumBatchingWindowInSeconds; FilterCriteria and Description must be unchanged. Today the window of 25 is still listed — this is the defect.
5. UpdatePipe(Name, RoleArn, Description='orders feed') and confirm the source object is untouched by a top-level-only update.
6. Kinesis leg: create a 1-shard stream and an SQS target, CreatePipe with SourceParameters={'KinesisStreamParameters': {'StartingPosition': 'LATEST', 'BatchSize': 5}}, DesiredState='STOPPED'; confirm neither MaximumRetryAttempts nor MaximumRecordAgeInSeconds is reported. UpdatePipe with {'KinesisStreamParameters': {'BatchSize': 5, 'MaximumRetryAttempts': 3}}, then with {'KinesisStreamParameters': {'BatchSize': 5, 'MaximumRetryAttempts': -1}}, then back to 3, then UpdatePipe with {'KinesisStreamParameters': {'BatchSize': 7}}: DescribePipe must then report {'BatchSize': 7, 'StartingPosition': 'LATEST'} only.
7. Re-replay both check ids to confirm the fix.
