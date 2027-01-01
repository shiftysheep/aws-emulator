Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: c7c0273c26741edb7d81fad348646cfb28cb8978

# lambda__s3__sqs: the disabled-SQS-event-source-mapping negative scenario never settles — the mapping's own measured delivery latency is never established, so neither the no-delivery window nor the re-enable catch-up is reachable

> _Note: this issue was identified against the code base at commit `c7c0273c26741edb7d81fad348646cfb28cb8978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1 — the SQS event-source-mapping disabled/re-enabled negative scenario reaches no verdict (check: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative).
AWS: recorded behavior only (Smithy models CreateEventSourceMapping/UpdateEventSourceMapping with Enabled and the EventSourceMappingConfiguration.State lifecycle, but states nothing about delivery timing). The recording shows: an ENABLED SQS event-source-mapping delivers a queued message and the function writes its report object to the S3 report bucket, which establishes the mapping's own measured delivery latency; the mapping is then DISABLED and, for a window sized from that measured latency, a message queued while it is disabled is NOT delivered (no new report object appears and the message stays in the queue); re-enabling the mapping then delivers exactly that message that was queued while it was disabled.
Emulator: the check is killed by the harness after 60 s with no verdict — 'Error: Check timed out after 60.0s'. The scenario cannot get past its first, positive leg: the enabled mapping's baseline delivery (the one that sizes the no-delivery window) never completes, so the disabled-window observation and the re-enable catch-up are never reached. Hypothesis: the SQS event-source-mapping poller never delivers the baseline message to the function, or the function's S3 report write never lands, so the check's wait for the first report object never resolves.
Why: a client that disables an event-source-mapping to stop consumption, and re-enables it expecting the backlog queued meanwhile to be drained, has no guarantee at all here — neither the suppression nor the catch-up is observable, and the enabled mapping's basic delivery is not demonstrated either.
Fix: the SQS event-source-mapping poller and its Enabled/State handling in the lambda event-source-mapping component (baseline delivery, suppression while disabled, and delivery of messages queued during the disabled window on re-enable). Open issue 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md carries the identically-named check under the lambda__pipes__sqs heading, and 20261208T132500Z-events-lambda-sqs-an-sqs-event-source-mapping--r5.md covers the delete-mapping variant; neither carries this check's replay key.

## Evidence
lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative -> 'Error: Check timed out after 60.0s'. The check creates an S3 report bucket, an execution role, an SQS queue and a function (REPORT_BUCKET/REPORT_PREFIX), then creates an ENABLED event-source-mapping with BatchSize=1 and waits for the first delivery's report object in order to size the subsequent no-delivery window; no verdict is ever reached, so the expected sequence (enabled delivery -> disabled window with no new report and the message retained -> re-enable delivers the message queued while disabled) is entirely unobserved.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Create an S3 bucket, an SQS queue, a Lambda execution role and a function configured with REPORT_BUCKET/REPORT_PREFIX that writes a report object per received record.
3. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, BatchSize=1, Enabled=True) and send a message; wait for the report object to appear in the bucket (this is the baseline delivery that never completes).
4. UpdateEventSourceMapping(Enabled=False), wait for the mapping to read Disabled, send a second message and confirm for the latency-sized window that no new report object appears and the message remains in the queue.
5. UpdateEventSourceMapping(Enabled=True) and confirm the message queued while the mapping was disabled is delivered.

## Resolution

Cause 1 is DECLINED as a per-run value: the whole of this report's evidence is one wall-clock
duration ("Error: Check timed out after 60.0s", with no assertion reached). No status, error
code, message or member of the create / calibrate / pause / resume sequence differs, and the
hypothesis the report records — that the poller never delivers the baseline message, or that the
function's report write never lands — does not reproduce.

Measured in process on this tree, in exactly the configuration the report describes (an S3 report
bucket, an SQS source queue, an execution role written with IAM's own `CreateRole` /
`AttachRolePolicy` (`AWSLambdaBasicExecutionRole`, `AWSLambdaSQSQueueExecutionRole`) /
`PutRolePolicy` (`s3:PutObject` on the bucket), a `python3.12` function created from a real .zip
whose handler writes one report object per record under its `REPORT_BUCKET`/`REPORT_PREFIX`
environment, and `CreateEventSourceMapping(BatchSize=1, Enabled=true)`): the function settles into
`Active` in ~0.59 s, the created mapping answers in ~0.02 s and settles from `Creating` into
`Enabled` in ~2.0 s (the transition span this emulator chooses), the calibration message is
reported in S3 ~1.22 s after `SendMessage` (the first delivery standing a `python3.12` environment
up), `Enabled=false` settles into `Disabled` in ~2.0 s with the message sent afterwards left
WAITING on the queue — (1, 0, 0) visible/in-flight/delayed, nothing invoked and nothing reported
over a window three times the measured delivery latency — and `Enabled=true` hands exactly that
withheld message over ~2.25 s later, the queue draining behind it. The whole four-leg contract
costs this emulator ~11.8 s in process, of which ~6 s is the three clock-owed transition spans.
What is left of the check's one-minute cap is spent by its own host-side sequence (its
`time.sleep(5)` poll granularity and the window it samples the absence over), not inside the
emulator.

The identically-keyed report 20261129T082445Z-lambda-s3-sqs-an-enabled-sqs-event-source--r2.md was
resolved the same way, and the one emulator-side latency defect found while tracing it — a first
delivery that built a second interpreter beside the one its function's provisioning was already
standing up — is still fixed here (`src/state/execution/warm_pool.rs`, pinned by
`tests/all/first_run_joins_its_environment_build.rs` and `tests/all/zz_timing_probe.rs`): the
calibration delivery above joins that one build.

Audited while tracing it and found already correct, so no handler changed: the poller armed by the
calls that create, change and report a mapping (`src/state/poller_supervision.rs`), the pass that
receives, invokes and deletes (`src/state/sqs_poller.rs`), the gate each pass reads the mapping's
`Enabled` setting through (`src/state/sqs_poller.rs::polling_targets`), the role the poller reads
the queue as (`src/state/event_source_authorization.rs`), and the transition spans themselves
(`src/state/event_source_mapping.rs`).

Newly pinned here, in the dimension the suites beside it did not reach — HOW MANY TIMES the gate is
driven:
`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/queue_mapping_gate_withholds_on_every_cycle.rs`
takes one mapping through repeated pause/resume cycles and requires each pause to withhold exactly
the messages sent during it (nothing taken off the queue, no report of the handler's) and each
resume to hand exactly those over, read through the objects the handler writes into Amazon S3.

RESIDUAL, recorded rather than left implicit: a replay of
`lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative` still ends in "Check timed out
after 60.0s" at the check's own `time.sleep(5)`. No call of the sequence is refused or answered
wrongly.
