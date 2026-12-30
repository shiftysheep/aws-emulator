Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.async-self-chain-stopped-by-recursion-guard-lands-in-dead-letter-queue lambda__sqs.async-self-chain-stopped-by-recursion-guard-sends-event-to-on-failure-queue lambda__sqs.sqs-loop-stopped-by-recursion-guard-moves-message-to-source-dead-letter-queue lambda__sqs.tenant-isolated-async-success-record-names-each-tenant lambda__sqs.tenant-isolated-async-failure-record-carries-tenant-and-error
Issue-Key: lambda__sqs.async-self-chain-stopped-by-recursion-guard-lands-in-dead-letter-queue|_collect#38|AssertionError|raise AssertionError(f"{what} never arrived; received {kept!r}")
Issue-Key: lambda__sqs.async-self-chain-stopped-by-recursion-guard-sends-event-to-on-failure-queue|_collect#36|AssertionError|raise AssertionError(f"{what} never arrived; received {kept!r}")
Issue-Key: lambda__sqs.sqs-loop-stopped-by-recursion-guard-moves-message-to-source-dead-letter-queue|_collect#32|AssertionError|raise AssertionError(f"{what} never arrived; received {kept!r}")
Issue-Key: lambda__sqs.tenant-isolated-async-success-record-names-each-tenant|run#27|AssertionError|assert context.get("tenantId") == tenant, (
Issue-Key: lambda__sqs.tenant-isolated-async-failure-record-carries-tenant-and-error|run#27|AssertionError|assert context.get("tenantId") == tenant, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# lambda: a recursion-guard-stopped invocation is never surfaced (no DLQ letter, no on-failure record, no source-queue dead-letter) and async destination records omit requestContext.tenantId

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Three causes in the asynchronous-invoke / recursion-guard plumbing.

Cause 1 of 3: an async self-invocation chain stopped by the recursion guard produces no dead-letter and no on-failure destination record.
AWS: when Lambda's recursive-invocation guard stops a self-chaining asynchronous invoke, the stopped event is treated as a failed invocation: it is written to the function's DeadLetterConfig queue, and - where an OnFailure destination is configured - an on-failure record for the same event is delivered to the destination. Recorded behavior only; the recordings show the stopped event arriving on both.
Emulator: both queues stay empty for the whole budget: "the stopped event in the dead-letter queue never arrived; received []" and "the stopped event's on-failure record never arrived; received []".
Why: the event Lambda refused to run is lost with no trace — an operator cannot see WHICH payload tripped the guard, and a consumer built to replay guard-stopped events from the DLQ has nothing to replay.
Fix: the recursion-guard drop path in the async invoke handler — route the stopped event to the DLQ and the OnFailure destination.
Traces: lambda__sqs.async-self-chain-stopped-by-recursion-guard-lands-in-dead-letter-queue, lambda__sqs.async-self-chain-stopped-by-recursion-guard-sends-event-to-on-failure-queue.

Cause 2 of 3: an SQS-driven loop stopped by the recursion guard leaves the message in the source queue instead of moving it to that queue's dead-letter queue.
AWS: when the guard stops a loop whose hop is an SQS send consumed by the function's event source mapping, the message is not deleted; it is redelivered until maxReceiveCount and then moved to the SOURCE queue's redrive dead-letter queue. Recorded behavior only; the recording shows the stopped message on the source queue's DLQ.
Emulator: "the stopped message in the source queue's dead-letter queue never arrived; received []".
Why: a looping message neither progresses nor parks — it is consumed invisibly, so the queue's redrive policy (the only place an operator looks for poison traffic) stays empty.
Fix: the recursion guard's interaction with the SQS event-source-mapping path — leave the message unacknowledged so redrive applies.
Traces: lambda__sqs.sqs-loop-stopped-by-recursion-guard-moves-message-to-source-dead-letter-queue.

Cause 3 of 3: the requestContext of an async destination record omits tenantId for a tenant-scoped invoke.
AWS: for an asynchronous invoke carrying a TenantId against a function whose tenancy is PER_TENANT, the OnSuccess and OnFailure destination records carry requestContext with exactly {requestId, functionArn, condition, approximateInvokeCount, tenantId}, where tenantId is the TenantId of that invoke. Reference: https://docs.aws.amazon.com/lambda/latest/dg/invocation-async-retain-records.html. Recorded behavior shows tenantId present on both record kinds.
Emulator: the record arrives but requestContext has no tenantId at all — "record for 'tenant-a' carried requestContext.tenantId None" (success) and "record for 'tenant-c' carried requestContext.tenantId None" (failure, condition RetriesExhausted).
Why: a multi-tenant consumer cannot attribute a success or failure record to the tenant that caused it; per-tenant accounting and isolation audits read every record as tenant-less.
Fix: the async destination record serializer — carry the invoke's TenantId into requestContext.tenantId.
Traces: lambda__sqs.tenant-isolated-async-success-record-names-each-tenant, lambda__sqs.tenant-isolated-async-failure-record-carries-tenant-and-error.

## Evidence
Cause 1 — Expected: the guard-stopped event appears on the function's DLQ and on its OnFailure destination. Actual: "the stopped event in the dead-letter queue never arrived; received []" / "the stopped event's on-failure record never arrived; received []".
Cause 2 — Expected: the stopped message is redriven to the source queue's dead-letter queue. Actual: "the stopped message in the source queue's dead-letter queue never arrived; received []".
Cause 3 — Expected: record requestContext == {requestId, functionArn, condition, approximateInvokeCount, tenantId} with tenantId == the invoke's TenantId. Actual: requestContext.tenantId is absent (None) on both the success and the failure record.

## Steps to Reproduce
Cause 1: deploy a function that re-invokes itself asynchronously, with a DeadLetterConfig queue and an OnFailure destination queue; invoke it until the recursion guard stops the chain; poll both queues — nothing arrives.
Cause 2: deploy a function whose handler re-sends to its own source queue (ESM-driven), with a redrive policy on the source queue; trigger the loop; the message never lands on the DLQ.
Cause 3: create a PER_TENANT function with OnSuccess/OnFailure SQS destinations; Invoke asynchronously with TenantId set; read the destination record's requestContext — tenantId is missing.
