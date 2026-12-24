Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-queue-policy-principal-normalisation-and-refusals
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-queue-policy-principal-normalisation-and-refusals sqs-set-queue-attributes-queue-arn-as-url-rejected sqs-queue-policy-array-principals-and-statement-limits
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SetQueueAttributes|4xx->2xx|$
Issue-Key: sqs|SetQueueAttributes|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: sqs|SetQueueAttributes|4xx->2xx|status
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$.Attributes.Policy
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# sqs: queue Policy is stored unvalidated and read back with re-shaped principals

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetQueueAttributes

## Description
Two independent root causes in the queue-Policy attribute. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 2: an unacceptable Policy document is accepted with 200 instead of refused ---
AWS: Smithy: Policy is a member of QueueAttributeName and SetQueueAttributes binds InvalidAttributeValue (client error, httpError 400, doc "A queue attribute value is invalid."). Recorded behavior for a Policy document SQS will not accept: 400 / __type com.amazonaws.sqs#InvalidAttributeValue / x-amzn-query-error "InvalidAttributeValue;Sender" / message "Invalid value for the parameter Policy." — entirely fixed text apart from the attribute name, which is the request's key.
Emulator: answers 200 with an empty body and no x-amzn-query-error header, i.e. it stores the document and reports success.
Why: this is a silent-acceptance fault on an access-control attribute. A caller that uploads a policy SQS would reject believes the grant is in force; the queue then carries a document AWS never would, so the emulator's authorization decisions diverge from AWS's for every later call, and a client's own validation tests pass against a policy that cannot exist.
Fix: the SetQueueAttributes handler's Policy validation — parse and validate the document before storing it and refuse with InvalidAttributeValue 'Invalid value for the parameter Policy.' (2 steps: also the ARN-as-URL fixture's set step).
Traces: sqs-queue-policy-principal-normalisation-and-refusals#task#10 (with sqs-set-queue-attributes-queue-arn-as-url-rejected#task#4).

--- Cause 2 of 2: a single-element Principal.AWS array is read back as an array instead of the scalar AWS normalises it to ---
AWS: recorded behavior only (the policy language is not in the Smithy model; the Policy attribute is a plain string in QueueAttributeMap). Recorded: when a policy statement's Principal.AWS is supplied as a one-element array, GetQueueAttributes reads the Policy back with that member COLLAPSED to the bare string — Principal: {"AWS": "<the single principal>"} — while multi-element arrays stay arrays. The stored document is AWS's normalised form, not the caller's literal bytes.
Emulator: reads the document back with the single-element array preserved — Principal: {"AWS": ["<the single principal>"]}.
Why: callers and infrastructure tools diff the policy they read back against the policy they intend; a one-element array that never collapses makes every read-back differ from AWS's, so a converged stack is reported as drifted on every plan/apply, and string comparisons of the policy document fail.
Fix: the queue Policy normalisation performed on store (or on projection in GetQueueAttributes) — collapse single-element Principal arrays to the scalar form as AWS does.
Traces: sqs-queue-policy-array-principals-and-statement-limits#task#3 (2 steps, with sqs-queue-policy-principal-normalisation-and-refusals#task#12).

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 969/1129 steps passed, 159 mismatched. Neither cluster below carries a stub_path or an owned_by.

Cause 1 — [mismatch] sqs-queue-policy-principal-normalisation-and-refusals#task#10, SetQueueAttributes, status expected 400, got 200, 2 affected steps:
  $: empty_body (expected {'__type': 'com.amazonaws.sqs#InvalidAttributeValue', 'message': 'Invalid value for the parameter Policy.'}, got {})
  $headers.x-amzn-query-error: missing (expected 'InvalidAttributeValue;Sender', got None)

Cause 2 — [mismatch] sqs-queue-policy-array-principals-and-statement-limits#task#3, GetQueueAttributes, status 200 -> 200, 2 affected steps:
  $.Attributes.Policy:
    expected '{"Version":"2012-10-17","Statement":[{"Sid":"p00","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"sqs:SendMessage","Resource":"<queue ARN>"}]}'
    got      '{"Version":"2012-10-17","Statement":[{"Sid":"p00","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::<account>:root"]},"Action":"sqs:SendMessage","Resource":"<queue ARN>"}]}'
  The difference is exactly the single-element array around the principal.

The Sid, account id, region and queue name above are this run's values; the requirements are the status and message template in Cause 1 and the scalar-collapse normalisation in Cause 2.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-queue-policy-principal-normalisation-and-refusals#task#10 (and sqs-set-queue-attributes-queue-arn-as-url-rejected#task#4): SetQueueAttributes with the fixture's unacceptable Policy document; expect 400, __type com.amazonaws.sqs#InvalidAttributeValue, x-amzn-query-error 'InvalidAttributeValue;Sender' and message 'Invalid value for the parameter Policy.', with the queue's Policy attribute unchanged.
4. Cause 2 — re-replay sqs-queue-policy-array-principals-and-statement-limits#task#3 (and sqs-queue-policy-principal-normalisation-and-refusals#task#12): SetQueueAttributes a Policy whose statement has Principal {"AWS": ["<one principal>"]}, then GetQueueAttributes Policy — the document read back must carry Principal {"AWS": "<one principal>"}, while a two-element array must stay an array.
