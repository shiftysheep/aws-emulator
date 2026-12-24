Issue-Source: trace-sweep-divergence
Issue-Trace: batch-consumable-resource-client-token-past-64-accepted
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-consumable-resource-client-token-past-64-accepted
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|UpdateConsumableResource|2xx->4xx|$.consumableResourceArn
Issue-Key: batch|UpdateConsumableResource|2xx->4xx|$.consumableResourceName
Issue-Key: batch|UpdateConsumableResource|2xx->4xx|$.totalQuantity
Issue-Key: batch|UpdateConsumableResource|2xx->4xx|status
Issue-Key: batch|DescribeConsumableResource|2xx->2xx|$.availableQuantity
Issue-Key: batch|DescribeConsumableResource|2xx->2xx|$.totalQuantity
Issue-Key: batch|UpdateConsumableResource|2xx->2xx|$.totalQuantity
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 2e74de7a113cc6a3d61a5efdbeed29ff7d0456e5

# batch consumable-resource quantity updates are refused and never applied (3 causes)

> _Note: this issue was identified against the code base at commit `2e74de7a113cc6a3d61a5efdbeed29ff7d0456e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConsumableResource

## Description
Three net-new causes on the Batch consumable-resource quantity surface, all observed on one fixture. Cause 1 is the refusal; causes 2 and 3 are the state and response consequences, each its own replay cluster.

Cause 1 of 3 — UpdateConsumableResource refuses a clientToken longer than 64 characters.
AWS: recorded behavior only. The recording shows a real UpdateConsumableResource call carrying a clientToken longer than 64 characters answered 200 with the full success body (consumableResourceName, consumableResourceArn, totalQuantity). Note that the on-disk model does carry a bound here — Smithy: UpdateConsumableResource.clientToken -> ClientRequestToken @length(min:1, max:64), @idempotencyToken — but the recording shows the service does NOT enforce it on this operation: the over-length token is accepted and used as the idempotency key. Where the recording and the model disagree about what the service actually does, the recording is the wire contract. The only modeled client error is ClientException (400).
Emulator: answers 400 ClientException with the message "1 validation error detected: Value '<token>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64" — a constraint refusal of a request AWS accepts. The whole success body (consumableResourceName, consumableResourceArn, totalQuantity) is therefore missing.
Why: a client that generates idempotency tokens longer than 64 characters (a common pattern — a UUID concatenated with a caller-supplied scope) has every quantity update rejected against the emulator while the same code succeeds against AWS. The refusal is indistinguishable from a real validation fault, so the client gives up rather than retrying.
Fix: the UpdateConsumableResource handler's input validation — drop the clientToken length check on this operation and accept the token as the idempotency key.
Traces: batch-consumable-resource-client-token-past-64-accepted#task#2 (also task#3).

Cause 2 of 3 — DescribeConsumableResource reports a stale totalQuantity/availableQuantity because the refused update never reached state.
AWS: Smithy: DescribeConsumableResource output totalQuantity/inUseQuantity/availableQuantity (Long). After an accepted UpdateConsumableResource, a read-back reports the post-update quantities; the recording shows totalQuantity 9 and availableQuantity 9 at this step.
Emulator: answers 200 but reports totalQuantity 4 and availableQuantity 4 — the pre-update values, because the update at cause 1 was refused and nothing was written to the consumable-resource's quantity state.
Why: a client that updates capacity and then reads it back sees the old number, so it believes its write silently did nothing and either loops or over-provisions.
Fix: the consumable-resource state — once cause 1's refusal is removed, the accepted update must be applied to totalQuantity and reflected in availableQuantity on read-back.
Traces: batch-consumable-resource-client-token-past-64-accepted#task#5 (also task#7).

Cause 3 of 3 — UpdateConsumableResource's own response echoes a totalQuantity that does not include the prior update.
AWS: Smithy: UpdateConsumableResource output totalQuantity (Long), required consumableResourceName/consumableResourceArn. The response reports the resource's total quantity AFTER this update is applied, accumulated over every previously accepted update; the recording shows 7 at this step.
Emulator: answers 200 but reports totalQuantity 2 — the value it would reach from the pre-update baseline, because the earlier update in the sequence was refused (cause 1) and so was never accumulated.
Why: the operation's own response is the cheapest place a client reads current capacity. A number that omits earlier accepted updates makes the caller's capacity arithmetic wrong without any error being raised.
Fix: the UpdateConsumableResource handler — compute the echoed totalQuantity from the stored quantity after applying this update, not from a baseline that skipped refused-but-valid updates.
Traces: batch-consumable-resource-client-token-past-64-accepted#task#6.

No open issue covers these: the clientToken-identity divergence on the same fixture (same client token, different parameters) is owned by 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md, which is a different cause and does not carry these replay keys.

## Evidence
Cause 1 (task#2, also task#3): expected status 200 with $.consumableResourceName='...-crlen-...', $.consumableResourceArn='arn:aws:batch:<region>:<account>:consumable-resource/<name>', $.totalQuantity=9; actual status 400 and all three members missing. Actual message: "1 validation error detected: Value '<clientToken>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64".
Cause 2 (task#5, also task#7): DescribeConsumableResource 200 vs 200 — $.totalQuantity expected 9, got 4; $.availableQuantity expected 9, got 4.
Cause 3 (task#6): UpdateConsumableResource 200 vs 200 — $.totalQuantity expected 7, got 2.
In every message quoted above the fixed text is the constraint sentence itself; the token value, resource name, ARN and the numbers are values taken from the request and from the emulator's state, not literals of the contract.

## Steps to Reproduce
1. Replay fixture batch-consumable-resource-client-token-past-64-accepted against the emulator.
2. Step task#2: UpdateConsumableResource for the consumable resource with a clientToken longer than 64 characters and a quantity change. Observe 400 ClientException instead of 200 with the success body.
3. Step task#5: DescribeConsumableResource for the same resource. Observe totalQuantity/availableQuantity still at the pre-update value.
4. Step task#6: UpdateConsumableResource again and observe the echoed totalQuantity short by the amount of the refused update.
