Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-create-queue-multi-attribute-refusal-precedence
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-create-queue-multi-attribute-refusal-precedence sqs-create-queue-refusal-precedence-malformed-values sqs-create-queue-refusal-precedence-out-of-range-values sqs-queue-attribute-refusal-precedence sqs-fifo-multi-attribute-refusal-precedence sqs-fifo-refusal-precedence-out-of-range-values sqs-fifo-set-queue-attributes-refusal-precedence-peel sqs-queue-policy-statement-condition-and-principal-limits sqs-set-queue-attributes-multi-attribute-refusal-precedence sqs-set-queue-attributes-refusal-order-and-policy-principal-forms sqs-set-queue-attributes-refusal-precedence-malformed-values sqs-set-queue-attributes-refusal-precedence-out-of-range-values sqs-set-queue-attributes-refusal-precedence-peel sqs-fifo-refusal-precedence-malformed-values
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|CreateQueue|4xx->4xx|$.__type
Issue-Key: sqs|CreateQueue|4xx->4xx|$.message
Issue-Key: sqs|CreateQueue|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.message
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.__type
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$headers.x-amzn-query-error
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: ca91f98c2430616c5f603e2c16977111a96e2244

# sqs multi-fault attribute refusals still name the wrong attribute and the wrong error class

> _Note: this issue was identified against the code base at commit `ca91f98c2430616c5f603e2c16977111a96e2244`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetQueueAttributes

## Description
When one CreateQueue or SetQueueAttributes request carries MORE THAN ONE unacceptable entry in its `Attributes` map, AWS answers for one specific entry; the emulator answers for a different one, and in two of the four clusters returns a different modelled error shape as well. 60 replayed steps across 22 fixtures fall in these four clusters. 4 causes, all in the attribute-validation path shared by the two operations.

This area was previously worked under the now-RESOLVED issue `20261231T014112Z-sqs-4-causes-createqueue-setqueueattributes-attribute-refusal-precedence.md`, whose Resolution section records a deliberate RESIDUAL of 51 still-failing steps and asserts the recordings are mutually contradictory under any single walk. A resolved issue owns no replay key, and these four clusters still diverge, so they are filed net-new. The key observation a re-opener needs is in cause 1 and cause 4: the recordings show the UNKNOWN-NAME refusal winning over a bad VALUE in these requests, which is the OPPOSITE of the order that resolution implemented (value-before-name) — so the selection rule is not a fixed class ranking in either direction.

Cause 1 of 4 — CreateQueue answers a bad VALUE where AWS answers the UNKNOWN NAME.
AWS: Smithy: CreateQueue declares both `com.amazonaws.sqs#InvalidAttributeName` and `com.amazonaws.sqs#InvalidAttributeValue` (client errors, HTTP 400, httpErrorDefaulted); the model states no evaluation order, so the selection is recorded behavior only. For a request whose Attributes carry an unrecognised attribute name alongside a recognised attribute with an unacceptable value, the recording is HTTP 400 with `__type` `com.amazonaws.sqs#InvalidAttributeName`, header `x-amzn-query-error: InvalidAttributeName;Sender`, and message `Unknown Attribute <Name>.` — fixed text `Unknown Attribute ` + `.`, with `<Name>` the unrecognised attribute name taken verbatim from the request (`Alpha` in this recording, which is a request value, not part of the template).
Emulator: answers HTTP 400 with `__type` `com.amazonaws.sqs#InvalidAttributeValue`, header `x-amzn-query-error: InvalidAttributeValue;Sender`, and message `Invalid value for the parameter <Attribute>.` naming the recognised attribute whose value it objected to instead.
Why: a client branches on the error CODE — `InvalidAttributeName` means 'this API version does not know that key, strip it', `InvalidAttributeValue` means 'that value is out of range, clamp it'. Getting the other code runs the wrong remediation: the caller clamps a value that was acceptable, re-submits with the unsupported key still present, and is refused again, looping.
Fix: the shared attribute validator reached from CreateQueue's handler (in the sqs service crate's refusal/validation module) — the entry the refusal is taken from, not the error text itself.
Traces: sqs-create-queue-multi-attribute-refusal-precedence#task#2 (cluster of 7: also sqs-create-queue-multi-attribute-refusal-precedence#task#6/#task#7, sqs-create-queue-refusal-precedence-malformed-values#task#4, sqs-create-queue-refusal-precedence-out-of-range-values#task#10, sqs-queue-attribute-refusal-precedence#task#3/#task#7).

Cause 2 of 4 — CreateQueue names the wrong attribute when several RECOGNISED attributes carry unacceptable values.
AWS: recorded behavior only (same two modelled errors, no modelled order). With several recognised attributes out of range in one request, the recording is HTTP 400, `InvalidAttributeValue`, message `Invalid value for the parameter <Attribute>.` — fixed text `Invalid value for the parameter ` + `.`, with `<Attribute>` the one attribute AWS adjudicates for this combination (`VisibilityTimeout` in this recording).
Emulator: same status and error class, but the message names a different attribute of the same request (`ReceiveMessageWaitTimeSeconds` here) — whichever its own walk reaches first.
Why: a fix-and-retry loop driven off the message corrects a different attribute than it would against AWS, so the number and order of refusals a caller walks through differs, and a caller that only repairs the named attribute never converges on the same first error AWS reports.
Fix: as cause 1, on CreateQueue's path.
Traces: sqs-create-queue-multi-attribute-refusal-precedence#task#4 (cluster of 9: also sqs-create-queue-multi-attribute-refusal-precedence#task#8, sqs-create-queue-refusal-precedence-malformed-values#task#3/#task#10, sqs-create-queue-refusal-precedence-out-of-range-values#task#2/#4/#5/#6, sqs-queue-attribute-refusal-precedence#task#9).

Cause 3 of 4 — SetQueueAttributes names the wrong attribute when several RECOGNISED attributes carry unacceptable values.
AWS: Smithy: SetQueueAttributes declares InvalidAttributeName and InvalidAttributeValue (both HTTP 400); order is recorded behavior only. The recording is HTTP 400, `InvalidAttributeValue`, message `Invalid value for the parameter <Attribute>.` naming the attribute AWS adjudicates (`SqsManagedSseEnabled` in this recording — i.e. a boolean-valued attribute is answered ahead of the numeric ones present in the same map).
Emulator: same status and class, message names a different attribute of the same request (`DelaySeconds` here).
Why: as cause 2, on the mutate path: an IaC/config layer that re-renders only the attribute it was told about repairs the wrong key and re-submits an otherwise unchanged map.
Fix: the shared attribute validator reached from SetQueueAttributes' handler.
Traces: sqs-fifo-multi-attribute-refusal-precedence#task#3 (cluster of 18: also sqs-fifo-multi-attribute-refusal-precedence#task#5/#task#9, sqs-fifo-refusal-precedence-out-of-range-values#task#2/#6/#9, sqs-fifo-set-queue-attributes-refusal-precedence-peel#task#3, sqs-queue-policy-statement-condition-and-principal-limits#task#9, sqs-set-queue-attributes-multi-attribute-refusal-precedence#task#2/#9/#15, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#5, sqs-set-queue-attributes-refusal-precedence-malformed-values#task#5/#task#7, sqs-set-queue-attributes-refusal-precedence-out-of-range-values#task#4/#task#6, sqs-set-queue-attributes-refusal-precedence-peel#task#2/#task#10).

Cause 4 of 4 — SetQueueAttributes answers a bad VALUE where AWS answers the UNKNOWN NAME (the SetQueueAttributes instance of cause 1, and the largest cluster in the corpus).
AWS: recorded behavior only for the order; both errors modelled at HTTP 400. For a map carrying an unrecognised attribute name alongside a recognised attribute with an unacceptable value, the recording is HTTP 400, `__type` `com.amazonaws.sqs#InvalidAttributeName`, header `x-amzn-query-error: InvalidAttributeName;Sender`, message `Unknown Attribute <Name>.` (`Gamma` in this recording is the request's own key, not fixed text).
Emulator: HTTP 400 with `__type` `com.amazonaws.sqs#InvalidAttributeValue`, `x-amzn-query-error: InvalidAttributeValue;Sender`, message `Invalid value for the parameter <Attribute>.`
Why: as cause 1 — the wrong error code sends SDK compatibility shims (which strip attributes a service rejects by NAME) down the wrong branch; they never strip, and the caller is refused forever.
Fix: as cause 3, on SetQueueAttributes' path.
Traces: sqs-fifo-refusal-precedence-malformed-values#task#10 (cluster of 26: also sqs-queue-attribute-refusal-precedence#task#11, sqs-set-queue-attributes-multi-attribute-refusal-precedence#task#4/#5/#10, sqs-set-queue-attributes-refusal-precedence-malformed-values#task#3/#4/#6/#8/#9/#10/#11/#12/#13/#14/#15, sqs-set-queue-attributes-refusal-precedence-out-of-range-values#task#2/#5/#7/#8/#9/#10/#11/#12/#13).

Also related but NOT covering these: `20261229T113334Z-sqs-queue-policy-limits-and-stored-policy-document.md` (open) owns the un-enforced queue-policy action-count limit, not which attribute a multi-fault map is refused for.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true; 1185 steps, 122 mismatched, score 89.6%). All four clusters: expected 400, got 400 — the divergence is which attribute/error class is reported.

Cause 1 — sqs-create-queue-multi-attribute-refusal-precedence#task#2 CreateQueue (7 affected steps):
  $.__type: expected 'com.amazonaws.sqs#InvalidAttributeName', got 'com.amazonaws.sqs#InvalidAttributeValue'
  $.message: expected 'Unknown Attribute Alpha.', got 'Invalid value for the parameter VisibilityTimeout.'
  $headers.x-amzn-query-error: expected 'InvalidAttributeName;Sender', got 'InvalidAttributeValue;Sender'

Cause 2 — sqs-create-queue-multi-attribute-refusal-precedence#task#4 CreateQueue (9 affected steps):
  $.message: expected 'Invalid value for the parameter VisibilityTimeout.', got 'Invalid value for the parameter ReceiveMessageWaitTimeSeconds.'

Cause 3 — sqs-fifo-multi-attribute-refusal-precedence#task#3 SetQueueAttributes (18 affected steps):
  $.message: expected 'Invalid value for the parameter SqsManagedSseEnabled.', got 'Invalid value for the parameter DelaySeconds.'

Cause 4 — sqs-fifo-refusal-precedence-malformed-values#task#10 SetQueueAttributes (26 affected steps):
  $.__type: expected 'com.amazonaws.sqs#InvalidAttributeName', got 'com.amazonaws.sqs#InvalidAttributeValue'
  $.message: expected 'Unknown Attribute Gamma.', got 'Invalid value for the parameter DelaySeconds.'
  $headers.x-amzn-query-error: expected 'InvalidAttributeName;Sender', got 'InvalidAttributeValue;Sender'

In the messages, `Unknown Attribute ` + `.` and `Invalid value for the parameter ` + `.` are the fixed text; `Alpha`/`Gamma` and the attribute names are values taken from the request's own Attributes map.

Model basis (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): CreateQueue errors include InvalidAttributeName and InvalidAttributeValue (errorKind client, httpError 400, httpErrorDefaulted); SetQueueAttributes errors include the same two plus OverLimit (403) and QueueDoesNotExist (400). The model declares no evaluation order, so which entry is adjudicated is recorded behavior only.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Cause 1: fixture sqs-create-queue-multi-attribute-refusal-precedence, step task#2 — CreateQueue whose Attributes carry an unrecognised name ('Alpha') alongside a recognised attribute with an unacceptable value; read $.__type, $.message and the x-amzn-query-error header. Expected InvalidAttributeName / 'Unknown Attribute Alpha.'
4. Cause 2: same fixture, step task#4 — CreateQueue with several recognised attributes out of range; read $.message. Expected 'Invalid value for the parameter VisibilityTimeout.'
5. Cause 3: fixture sqs-fifo-multi-attribute-refusal-precedence, step task#3 — SetQueueAttributes with several recognised attributes unacceptable; read $.message. Expected 'Invalid value for the parameter SqsManagedSseEnabled.'
6. Cause 4: fixture sqs-fifo-refusal-precedence-malformed-values, step task#10 — SetQueueAttributes with an unrecognised name ('Gamma') alongside a malformed recognised value; read $.__type, $.message and x-amzn-query-error. Expected InvalidAttributeName / 'Unknown Attribute Gamma.'
7. Note the contradiction with the resolved issue's implemented value-before-name order: steps 3 and 6 require the unknown NAME to win.
