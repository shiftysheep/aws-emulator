Issue-Source: trace-sweep-divergence
Issue-Trace: batch-consumable-resource-client-token-past-64-accepted
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-consumable-resource-client-token-past-64-accepted batch-service-job-queue-input-validation
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|UpdateConsumableResource|4xx->4xx|$.message
Issue-Key: batch|DescribeServiceJob|2xx->2xx|$.status
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: e07ba2bf14c3d4e7d77ced26db019cb0f1268742

# batch consumable-resource client-token conflict refusal and service-job lifecycle diverge (2 causes)

> _Note: this issue was identified against the code base at commit `e07ba2bf14c3d4e7d77ced26db019cb0f1268742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConsumableResource

## Description
Two net-new wire divergences on AWS Batch that no open issue carries the replay key for. Each is a separate defect and must be closed separately.

Cause 1 of 2: UpdateConsumableResource answers the clientToken length-constraint refusal where AWS answers the client-token/parameter-conflict refusal.
AWS: Smithy (com-amazonaws-batch-awsbatchv20160810): UpdateConsumableResource.clientToken -> ClientRequestToken @length(min 1, max 64), @idempotencyToken; the only modeled client error is ClientException (httpError 400). Recorded behavior: the service does NOT enforce that length bound on this operation — the same over-length token is accepted earlier in the recording and used as the idempotency key — and when that token is replayed with DIFFERENT parameters the request is refused HTTP 400 with the message "Consumable resource update requests cannot have the same client token with different parameters." That whole sentence is fixed text: it interpolates nothing from the request or from state.
Emulator: answers HTTP 400 as well, but with the generic constraint sentence "1 validation error detected: Value '<clientToken>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64". Here the fixed text is the "1 validation error detected: Value '...' at '<member>' failed to satisfy constraint: ..." template and the token value is interpolated from the request — i.e. a length check that AWS does not apply on this operation fires first, so the idempotency-conflict branch is never reached and its message is never produced.
Why: ClientException is the generic Batch client error, so the message text is the only discriminator for an idempotency conflict. A client that branches on (or logs, or asserts on) the conflict wording sees a request-validation complaint about its token instead, concludes its token format is wrong, and never learns that it reused a token with different parameters — the one condition it could fix by minting a fresh token.
Fix: the UpdateConsumableResource handler's clientToken handling and the ordering of its checks — do not reject the token on length on this operation, and emit Batch's fixed conflict sentence when a stored token is replayed with different parameters.
Traces: batch-consumable-resource-client-token-past-64-accepted#task#4. Related but NOT covering: open issue 20261218T145737Z-batch-consumable-resource-quantity-updates-are-refused-and.md owns the 200->400 refusal and the stale-quantity consequences on task#2/#3/#5/#6/#7 of this same fixture but carries no key for task#4; open issue 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md describes the conflict wording on a DIFFERENT fixture (batch-consumable-resource-update-repeated-client-token-applies-once#task#5) where the emulator emitted a different wrong sentence.

Cause 2 of 2: a service job submitted to an enabled service job queue goes straight to a terminal FAILED instead of progressing through RUNNABLE.
AWS: Smithy: DescribeServiceJob output member status targets ServiceJobStatus (required) with values [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]; SubmitServiceJob answers 200 with jobId/jobArn/jobName. Recorded behavior: after an accepted SubmitServiceJob into a valid, enabled service job queue, DescribeServiceJob on the returned jobId reports status RUNNABLE, and a poll on that job converges on RUNNABLE — the job is queued and schedulable, not failed.
Emulator: answers HTTP 200 but reports status FAILED for that job, and the replay's poll gave up after 2 attempts because FAILED is a fail_on state. Hypothesis: the service-job lifecycle never enters the queued/runnable phase and the job is marked terminal at (or immediately after) submission.
Why: FAILED is terminal, so every client that submits a service job and waits for it to become RUNNABLE/RUNNING (the normal submit-then-wait pattern, and what any orchestration or test harness does) observes an immediate, unexplained failure and stops; no statusReason tells it why, and no retry can recover because the job never leaves the terminal state. The entire service-job plane is unusable for anything past submission.
Fix: the service-job lifecycle in the SubmitServiceJob handler and the state it writes, plus what DescribeServiceJob serves from it — an accepted submission must land in SUBMITTED/PENDING and reach RUNNABLE while the queue is enabled, rather than being recorded as FAILED.
Traces: batch-service-job-queue-input-validation#task#14 (also #task#15, the poll on the same job).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (38 fixtures, 358 steps, 328 passed, score 91.6%). Expected = recorded AWS response, actual = emulator response.

Cause 1 — UpdateConsumableResource, fixture batch-consumable-resource-client-token-past-64-accepted, step task#4: status 400 vs 400; $.message expected 'Consumable resource update requests cannot have the same client token with different parameters.', got "1 validation error detected: Value 'token-over-max-<...>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64". In the expected message every word is fixed text. In the actual message the constraint template is fixed text and the quoted token is a value taken from the request — no part of it is a contract literal.

Cause 2 — DescribeServiceJob, fixture batch-service-job-queue-input-validation, step task#14 (cluster also covers task#15): status 200 vs 200; $.status expected 'RUNNABLE', got 'FAILED'; on task#15 the poll reports "'FAILED' is in fail_on after 2 attempt(s) (expected 'RUNNABLE', got 'FAILED')".

Model evidence (services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json): UpdateConsumableResource.clientToken -> ClientRequestToken @length(1..64) @idempotencyToken, errors ClientException(400)/ServerException(500), http POST /v1/updateconsumableresource code 200; DescribeServiceJob output status -> ServiceJobStatus required enum [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]; SubmitServiceJob output jobArn/jobName/jobId, http code 200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: fixture batch-consumable-resource-client-token-past-64-accepted, step task#4 — UpdateConsumableResource replaying a clientToken longer than 64 characters that was already used with different parameters. Expect HTTP 400 ClientException with the message 'Consumable resource update requests cannot have the same client token with different parameters.'; observe the generic "1 validation error detected: ... 'clientToken' ... length less than or equal to 64" sentence instead.
3. Cause 2: fixture batch-service-job-queue-input-validation, step task#14 — DescribeServiceJob for the jobId returned by the accepted SubmitServiceJob. Expect $.status 'RUNNABLE'; observe 'FAILED'. Step task#15 polls the same job and must converge on RUNNABLE instead of failing on the terminal FAILED state.
