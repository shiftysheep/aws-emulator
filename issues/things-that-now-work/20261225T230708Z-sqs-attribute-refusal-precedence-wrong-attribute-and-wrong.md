Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-create-queue-multi-attribute-refusal-precedence
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-create-queue-multi-attribute-refusal-precedence sqs-create-queue-refusal-precedence-malformed-values sqs-create-queue-refusal-precedence-out-of-range-values sqs-queue-attribute-refusal-precedence sqs-fifo-multi-attribute-refusal-precedence sqs-fifo-refusal-precedence-malformed-values sqs-set-queue-attributes-multi-attribute-refusal-precedence sqs-set-queue-attributes-refusal-precedence-malformed-values sqs-set-queue-attributes-refusal-precedence-out-of-range-values sqs-fifo-refusal-precedence-out-of-range-values sqs-fifo-set-queue-attributes-refusal-precedence-peel sqs-queue-policy-statement-condition-and-principal-limits sqs-set-queue-attributes-refusal-order-and-policy-principal-forms sqs-set-queue-attributes-refusal-precedence-peel
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|CreateQueue|4xx->4xx|$.message
Issue-Key: sqs|CreateQueue|4xx->4xx|$.__type
Issue-Key: sqs|CreateQueue|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.__type
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.message
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$headers.x-amzn-query-error
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: f48cc3fb449121217109e25be7c2d1ae55f4944d

# sqs attribute refusal precedence: wrong attribute and wrong error code chosen when an Attributes map carries several faults

> _Note: this issue was identified against the code base at commit `f48cc3fb449121217109e25be7c2d1ae55f4944d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQueue

## Description
Four distinct root causes, all in the ONE shared queue-attribute validator `state::validate_attributes` (services/service-com-amazonaws-sqs-amazonsqs/src/state/refusals.rs) that both CreateQueue and SetQueueAttributes call. When an `Attributes` map carries MORE THAN ONE faulty entry, AWS refuses the call for exactly one of them, and the emulator picks a different one — and in two of the four cases a different ERROR CODE as a result. 82 replayed steps across 11 fixtures diverge on this. All four causes must be closed.

The general shape: the emulator ranks a map's faults by a fault CLASS order (`created_fault_position` / `written_fault_position`: UnsupportedValue, then MalformedValue, then Name, then OutOfBoundsValue, then UnchangeableValue — with request-insertion order as the write-side tie-break), and that ranking is not the one AWS applies. Only the SELECTION diverges: every message the emulator emits already uses the right template, it just names the wrong attribute, and for an unknown name it emits the value error instead of the name error.

Cause 1 of 4 — a CREATE carrying an unreadable flag value beside an out-of-range number is refused for the FLAG, where AWS refuses for the NUMBER.
AWS: CreateQueue models both InvalidAttributeName and InvalidAttributeValue (Smithy: CreateQueue errors InvalidAttributeName HTTP 400 [defaulted], InvalidAttributeValue HTTP 400 [defaulted]; the per-attribute ranking is not modelled, so this is recorded behavior only). The recorded response is HTTP 400, `__type` `com.amazonaws.sqs#InvalidAttributeValue`, message `Invalid value for the parameter VisibilityTimeout.` — fixed text `Invalid value for the parameter ` + the ATTRIBUTE NAME AWS chose + `.`; the attribute name is the only variable part and it is taken from the request's map. AWS names the attribute whose value fell outside a published bound (VisibilityTimeout, `@range 0..43200` per the Attributes documentation) ahead of the one whose text could not be read as its form at all (SqsManagedSseEnabled, a two-word flag).
Emulator: HTTP 400, same code and template, but message `Invalid value for the parameter SqsManagedSseEnabled.` — it answered the flag, because `created_fault_position` ranks MalformedValue (1) ahead of OutOfBoundsValue (3).
Why: a client that reads the refused attribute out of the message to point its user at the parameter to fix is sent to a different attribute than AWS names, so a create that AWS reports as a VisibilityTimeout problem is reported as an encryption-flag problem, and a retry loop that corrects the attribute AWS named never makes progress.
Hypothesis: on a create AWS judges a value it READ and found out of bounds before one it could not read, i.e. the reverse of the emulator's class order for those two classes.
Fix: the fault-class ranking a create applies, in the shared attribute validator (`created_fault_position`).
Traces: sqs-create-queue-multi-attribute-refusal-precedence#task#3 (11 steps; also sqs-create-queue-refusal-precedence-malformed-values#task#3, sqs-create-queue-refusal-precedence-out-of-range-values#task#4, sqs-queue-attribute-refusal-precedence#task#9).

Cause 2 of 4 — a CREATE carrying an UNKNOWN attribute name beside a malformed Policy document is refused as an invalid VALUE, where AWS refuses as an invalid NAME.
AWS: HTTP 400, `__type` `com.amazonaws.sqs#InvalidAttributeName`, message `Unknown Attribute Alpha.` and header `x-amzn-query-error: InvalidAttributeName;Sender`. Fixed text: `Unknown Attribute ` + the unrecognised attribute name from the request's map + `.`; `Alpha` is that request's value for the variable part, not part of the template. Smithy: InvalidAttributeName is modelled on CreateQueue ("The specified attribute doesn't exist.", HTTP 400); the precedence itself is recorded behavior only. AWS answers the unrecognised NAME ahead of a `Policy` value it could not read as a document.
Emulator: HTTP 400 but `__type` `com.amazonaws.sqs#InvalidAttributeValue`, message `Invalid value for the parameter Policy.`, header `x-amzn-query-error: InvalidAttributeValue;Sender` — the Policy document fault is classed MalformedValue (rank 1) and so outranks the unknown name (rank 2).
Why: the error CODE, not just the text, is wrong: a client branching on InvalidAttributeName (a typo in an attribute key, unfixable by retry) versus InvalidAttributeValue (a bad value) takes the wrong branch, and the attribute key AWS rejected is never reported at all.
Fix: the position of the Name class relative to the document/value classes in the create's ranking, in the shared attribute validator.
Traces: sqs-create-queue-multi-attribute-refusal-precedence#task#7 (9 steps; also sqs-create-queue-refusal-precedence-malformed-values#task#4, sqs-create-queue-refusal-precedence-out-of-range-values#task#2, sqs-queue-attribute-refusal-precedence#task#4).

Cause 3 of 4 — a WRITE (SetQueueAttributes) carrying an UNKNOWN attribute name beside a faulty MessageRetentionPeriod value is refused as an invalid VALUE, where AWS refuses as an invalid NAME.
AWS: HTTP 400, `__type` `com.amazonaws.sqs#InvalidAttributeName`, message `Unknown Attribute Alpha.` (same template as Cause 2: fixed `Unknown Attribute ` + the unrecognised key + `.`), header `x-amzn-query-error: InvalidAttributeName;Sender`. Smithy: SetQueueAttributes models InvalidAttributeName (HTTP 400 [defaulted]) alongside InvalidAttributeValue; the ordering is recorded behavior only. AWS answers the unrecognised NAME whatever order the request wrote its keys in.
Emulator: HTTP 400, `__type` `com.amazonaws.sqs#InvalidAttributeValue`, message `Invalid value for the parameter MessageRetentionPeriod.`, header `x-amzn-query-error: InvalidAttributeValue;Sender` — on a write `written_fault_position` collapses Name, MalformedValue and OutOfBoundsValue into one rank and breaks the tie by the order the request wrote the keys, so whichever faulty value preceded the unknown key wins.
Why: same wrong-code consequence as Cause 2, now on the write path and now ORDER-DEPENDENT: the same pair of faults written in the other key order produces a different code, so a client cannot classify the refusal at all.
Fix: lift the Name class out of the request-order tie-break on the write path, in the shared attribute validator (`written_fault_position`).
Traces: sqs-fifo-multi-attribute-refusal-precedence#task#2 (24 steps; also sqs-set-queue-attributes-multi-attribute-refusal-precedence#task#3, sqs-set-queue-attributes-refusal-precedence-malformed-values#task#4, sqs-set-queue-attributes-refusal-precedence-out-of-range-values#task#2, sqs-queue-attribute-refusal-precedence#task#11).

Cause 4 of 4 — a WRITE carrying several faulty values is refused for whichever the request wrote first, where AWS refuses for the flag attribute regardless of key order.
AWS: HTTP 400, `__type` `com.amazonaws.sqs#InvalidAttributeValue`, message `Invalid value for the parameter SqsManagedSseEnabled.` — fixed text `Invalid value for the parameter ` + the attribute AWS chose + `.`. Recorded behavior only (no modelled ranking): AWS names the flag whose text is neither of its two words ahead of MessageRetentionPeriod's faulty value.
Emulator: HTTP 400, same code and template, message `Invalid value for the parameter MessageRetentionPeriod.` — both faults land in the same write-side rank, so the request's insertion order decides and the retention period, written first, is named.
Why: the attribute named in the refusal is not the one AWS names, and because the emulator's choice is request-order-dependent the same malformed map yields two different messages depending on key order — a client cannot rely on the message to identify the parameter to fix.
Hypothesis: on a write AWS applies a fault-class order of its own (flag/unreadable-form ahead of a read-but-out-of-bounds number) rather than the request's key order; the emulator's own doc comment asserts request order from a recording, so that assumption is what needs revisiting.
Fix: the write-side fault ranking in the shared attribute validator (`written_fault_position` and its request-index tie-break).
Traces: sqs-fifo-multi-attribute-refusal-precedence#task#3 (38 steps; also sqs-set-queue-attributes-multi-attribute-refusal-precedence#task#5, sqs-fifo-refusal-precedence-malformed-values#task#3, sqs-fifo-refusal-precedence-out-of-range-values#task#2, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#5, sqs-queue-policy-statement-condition-and-principal-limits#task#9).

Related but NOT covering these: open issue 20261109T185037Z-sqs-7-net-new-causes-redrive-move-task-identity.md touches SQS attribute refusal CODES (an oversized Policy answered InvalidAttributeValue instead of OverLimit) but is about which code one single fault earns, not about which of SEVERAL faults a map is refused for; none of the four causes here is covered by it. The replay reports no owning issue for any of these four clusters.

## Evidence
Replay of trace set simparity-wire-aws-v1 (98 fixtures, 1129 steps, 1038 passed, 90 mismatched). Four net-new sqs clusters, 82 steps:

Cause 1 (CreateQueue, 11 steps, representative sqs-create-queue-multi-attribute-refusal-precedence#task#3): status 400 == 400; $.message expected 'Invalid value for the parameter VisibilityTimeout.', got 'Invalid value for the parameter SqsManagedSseEnabled.'

Cause 2 (CreateQueue, 9 steps, representative sqs-create-queue-multi-attribute-refusal-precedence#task#7): status 400 == 400; $.__type expected 'com.amazonaws.sqs#InvalidAttributeName', got 'com.amazonaws.sqs#InvalidAttributeValue'; $.message expected 'Unknown Attribute Alpha.', got 'Invalid value for the parameter Policy.'; $headers.x-amzn-query-error expected 'InvalidAttributeName;Sender', got 'InvalidAttributeValue;Sender'

Cause 3 (SetQueueAttributes, 24 steps, representative sqs-fifo-multi-attribute-refusal-precedence#task#2): status 400 == 400; $.__type expected 'com.amazonaws.sqs#InvalidAttributeName', got 'com.amazonaws.sqs#InvalidAttributeValue'; $.message expected 'Unknown Attribute Alpha.', got 'Invalid value for the parameter MessageRetentionPeriod.'; $headers.x-amzn-query-error expected 'InvalidAttributeName;Sender', got 'InvalidAttributeValue;Sender'

Cause 4 (SetQueueAttributes, 38 steps, representative sqs-fifo-multi-attribute-refusal-precedence#task#3): status 400 == 400; $.message expected 'Invalid value for the parameter SqsManagedSseEnabled.', got 'Invalid value for the parameter MessageRetentionPeriod.'

Model checked: smithy_query(operation="CreateQueue,SetQueueAttributes") — both bind InvalidAttributeName (HTTP 400, defaulted) and InvalidAttributeValue (HTTP 400, defaulted); SetQueueAttributes additionally binds OverLimit (403). Neither error documents a per-attribute precedence, so the precedence itself is recorded behavior.

Implementation cited: services/service-com-amazonaws-sqs-amazonsqs/src/state/refusals.rs lines 453-475 (validate_attributes), 530-538 (created_fault_position), 549-557 (written_fault_position), 593-645 (attribute_refusal), 741-854 (check_attribute_value / value_form_fault / document_fault); called from services/service-com-amazonaws-sqs-amazonsqs/src/ops/create_queue.rs line 299.

## Steps to Reproduce
Cause 1: CreateQueue with Attributes containing BOTH VisibilityTimeout set to an integer outside 0..43200 AND SqsManagedSseEnabled set to text that is neither 'true' nor 'false'; read $.message — AWS names VisibilityTimeout, the emulator names SqsManagedSseEnabled. Repeat with the two keys in the opposite order: AWS's answer is unchanged.

Cause 2: CreateQueue with Attributes containing an unrecognised attribute key (e.g. 'Alpha') alongside a Policy value that is not a JSON document; read the HTTP status, $.__type, $.message and the x-amzn-query-error header — AWS answers InvalidAttributeName / 'Unknown Attribute Alpha.', the emulator answers InvalidAttributeValue / 'Invalid value for the parameter Policy.'

Cause 3: CreateQueue a queue, then SetQueueAttributes on it with Attributes containing an unrecognised attribute key (e.g. 'Alpha') alongside a faulty MessageRetentionPeriod value, with the faulty value written BEFORE the unknown key; read $.__type, $.message and x-amzn-query-error — AWS answers InvalidAttributeName / 'Unknown Attribute Alpha.' in either key order, the emulator answers InvalidAttributeValue naming MessageRetentionPeriod.

Cause 4: SetQueueAttributes on an existing queue with Attributes containing BOTH a faulty MessageRetentionPeriod value and SqsManagedSseEnabled set to text that is neither 'true' nor 'false', retention period written first; read $.message — AWS names SqsManagedSseEnabled, the emulator names MessageRetentionPeriod. Swap the key order to see the emulator's answer change while AWS's does not.

## Resolution

All four numbered causes are CLOSED. `state::validate_attributes` no longer ranks a map's faults by the old class order with the request's key order as a tie-break; it judges them by the class each fault falls in — a value outside a published value set first; then, on a write, text no value of the attribute's form could be read in; then a value read and found ABOVE the largest its attribute takes, standing in one band with a name the call does not have for the queue it addresses, the band settled between the attribute names as written; then, on a create, that unreadable text; then a value read and found BELOW the smallest; and last the one change no queue admits — with the attribute the model's own list of queue-attribute names names first inside one class. A number carrying a sign is text that could not be read rather than a number out of range, which is the distinction two of the causes turn on. Each cause's recorded map is pinned by an exact (code, sentence) row in services/service-com-amazonaws-sqs-amazonsqs/tests/all/zz_hash_probe2.rs, beside a sibling row carrying the same classes on other attributes with other values.

RESIDUAL, DECLINED: the same replay keys cover recorded maps this rule does not reproduce — 53 of the originally 68 steps still diverge, and the six `Issue-Key` lines above therefore still read `still_failing`. Those maps are answered by neither the fault classes, the request's key order nor any published attribute list: two recorded writes whose entries fall in the same classes (an unreadable flag beside a number below its minimum) are answered for different attributes, and a recorded create pairing an unrecognised key with unreadable text is answered for the text where another, differing only in a third entry, is answered for the key. The selection for those maps follows Amazon SQS's own internal evaluation order, which no rule derivable from the model, the documentation or the recordings reproduces; they are left to a future finding that can state one. Anyone re-opening this area should start from that evidence rather than from the four causes above.
