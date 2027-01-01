Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-attribute-refusal-precedence-in-both-key-orders
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-attribute-refusal-precedence-in-both-key-orders sqs-fifo-refusal-precedence-malformed-values sqs-fifo-refusal-precedence-out-of-range-values sqs-queue-policy-statement-condition-and-principal-limits sqs-set-queue-attributes-multi-attribute-refusal-precedence sqs-set-queue-attributes-refusal-precedence-malformed-values sqs-set-queue-attributes-refusal-precedence-out-of-range-values sqs-set-queue-attributes-refusal-precedence-peel sqs-set-queue-attributes-refusal-order-and-policy-principal-forms sqs-create-queue-refusal-precedence-out-of-range-values sqs-queue-attribute-refusal-precedence sqs-create-queue-refusal-precedence-malformed-values
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.message
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.__type
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|CreateQueue|4xx->4xx|$.message
Issue-Key: sqs|CreateQueue|4xx->4xx|$.__type
Issue-Key: sqs|CreateQueue|4xx->4xx|$headers.x-amzn-query-error
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9b33fe85146bd3bbe46eba4fc9a11b4454790ee6

# sqs: 4 causes — CreateQueue/SetQueueAttributes attribute refusal precedence names the wrong attribute and the wrong error class

> _Note: this issue was identified against the code base at commit `9b33fe85146bd3bbe46eba4fc9a11b4454790ee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetQueueAttributes

## Description
Four net-new causes, all in the attribute-validation path shared by CreateQueue and SetQueueAttributes: when one request carries MORE THAN ONE unacceptable attribute, AWS refuses on a fixed, attribute-ordered precedence, and the emulator refuses on whatever its own map iteration reaches first. The result is a refusal that names a different attribute — and in two of the four causes a different modelled error shape — than AWS returns for the identical request. 59 replayed steps across 11 fixtures fall in these four clusters.

Cause 1 of 4: SetQueueAttributes with both RedrivePolicy and RedriveAllowPolicy unacceptable refuses on RedrivePolicy, and the RedriveAllowPolicy reason sentence is not AWS's.
AWS: recorded behavior only (the Smithy model binds InvalidAttributeValue/InvalidAttributeName to SetQueueAttributes but states no evaluation order). The recording shows HTTP 400 with the message 'Invalid value for the parameter RedriveAllowPolicy. Reason: Amazon SQS can't create the redrive allow policy, as it’s in an unsupported format.' Fixed text: 'Invalid value for the parameter ' + '. Reason: Amazon SQS can't create the redrive allow policy, as it’s in an unsupported format.' (note the typographic apostrophe in 'it’s'); the only variable part is the attribute name taken from the request. So RedriveAllowPolicy is adjudicated BEFORE RedrivePolicy, and a malformed redrive-allow-policy has its own reason sentence.
Emulator: answers HTTP 400 with 'Invalid value for the parameter RedrivePolicy. Reason: Redrive policy is not a valid JSON map.' — it names the other attribute and uses its own redrive-policy reason sentence for it.
Why: a client that reads the refused parameter name out of the message (or a template/IaC layer that re-renders only the attribute it was told about) fixes the wrong attribute, re-submits, and is refused again; a caller whose RedriveAllowPolicy is the real defect is never told so.
Fix: the attribute-validation ordering in the SetQueueAttributes handler (adjudicate RedriveAllowPolicy ahead of RedrivePolicy) plus the RedriveAllowPolicy reason sentence in its validator.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#5 (cluster of 24: also task#6, task#12; sqs-fifo-refusal-precedence-malformed-values#task#3/#task#7; sqs-fifo-refusal-precedence-out-of-range-values#task#4/#task#6/#task#9; sqs-queue-policy-statement-condition-and-principal-limits#task#9; sqs-set-queue-attributes-multi-attribute-refusal-precedence#task#6/#11/#13/#14; sqs-set-queue-attributes-refusal-precedence-malformed-values#task#5/#7/#8/#14/#15; sqs-set-queue-attributes-refusal-precedence-out-of-range-values#task#3/#8/#11; sqs-set-queue-attributes-refusal-precedence-peel#task#8/#9/#10).

Cause 2 of 4: SetQueueAttributes refuses an unknown attribute NAME ahead of a known attribute's bad VALUE, so the wrong error shape is returned.
AWS: recorded behavior only for the ordering; Smithy: SetQueueAttributes errors include InvalidAttributeValue and InvalidAttributeName, both HTTP 400. For a request carrying both an unknown attribute name and a known attribute with an out-of-range value, the recording shows HTTP 400, __type 'com.amazonaws.sqs#InvalidAttributeValue', header x-amzn-query-error 'InvalidAttributeValue;Sender' and message 'Invalid value for the parameter ReceiveMessageWaitTimeSeconds.' Fixed text: 'Invalid value for the parameter ' + '.'; the variable part is the member name from the request. Value errors on known attributes therefore take precedence over unknown names.
Emulator: answers HTTP 400 with __type 'com.amazonaws.sqs#InvalidAttributeName', x-amzn-query-error 'InvalidAttributeName;Sender' and message 'Unknown Attribute Bogus.' — the unknown-name check runs first and the modelled error shape is the wrong one.
Why: a client branching on the error code (InvalidAttributeValue vs InvalidAttributeName) takes the wrong branch — retry/clean-up logic keyed to 'drop the unsupported attribute' runs when the real defect is a value it must clamp, and vice versa.
Fix: the SetQueueAttributes validation order — validate values of recognised attributes before rejecting unrecognised names — in the shared attribute validator.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#14 (cluster of 20: also sqs-fifo-refusal-precedence-malformed-values#task#5/#10; sqs-set-queue-attributes-multi-attribute-refusal-precedence#task#3/#4/#8/#10/#15; sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#4; sqs-set-queue-attributes-refusal-precedence-malformed-values#task#3/#4/#6/#9/#11/#12/#13; sqs-set-queue-attributes-refusal-precedence-out-of-range-values#task#2/#4/#6/#10).

Cause 3 of 4: CreateQueue picks the wrong attribute when several KNOWN attributes carry out-of-range values.
AWS: recorded behavior only. For a CreateQueue whose Attributes carry more than one out-of-range value, the recording shows HTTP 400 with message 'Invalid value for the parameter DelaySeconds.' — DelaySeconds is adjudicated ahead of VisibilityTimeout. Fixed text: 'Invalid value for the parameter ' + '.'; the variable part is the attribute name, taken from the request.
Emulator: answers HTTP 400 with 'Invalid value for the parameter VisibilityTimeout.' — same status and error class, but it names the attribute its own iteration reached first.
Why: the caller is told to correct an attribute that is not the one AWS would have objected to first, so a fix-and-retry loop driven by the message walks a different (and in an unordered-map emulator, non-deterministic) sequence of refusals than it does against AWS.
Fix: the CreateQueue attribute validator — adjudicate attributes in AWS's fixed order rather than map order.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#15 (cluster of 6: also task#16; sqs-create-queue-refusal-precedence-out-of-range-values#task#3/#5/#6; sqs-queue-attribute-refusal-precedence#task#9).

Cause 4 of 4: CreateQueue refuses an unknown attribute NAME ahead of a known attribute's bad VALUE (the CreateQueue instance of cause 2).
AWS: recorded behavior only for the ordering; Smithy: CreateQueue errors include InvalidAttributeValue and InvalidAttributeName, both HTTP 400. The recording shows HTTP 400, __type 'com.amazonaws.sqs#InvalidAttributeValue', x-amzn-query-error 'InvalidAttributeValue;Sender' and message 'Invalid value for the parameter DelaySeconds.'
Emulator: answers HTTP 400, __type 'com.amazonaws.sqs#InvalidAttributeName', x-amzn-query-error 'InvalidAttributeName;Sender' and message 'Unknown Attribute Theta.' (fixed text 'Unknown Attribute ' + '.' with the unrecognised name from the request) — the unknown-name check again preempts value validation.
Why: as cause 2, on the create path: a caller that passes an unsupported attribute alongside a bad value sees the queue refused for the wrong reason and with the wrong error code, so SDK retry/compat shims that strip unsupported attributes never trigger.
Fix: the CreateQueue validation order in the shared attribute validator.
Traces: sqs-create-queue-refusal-precedence-malformed-values#task#2 (cluster of 9: also task#5/#10; sqs-create-queue-refusal-precedence-out-of-range-values#task#2/#4/#7/#8; sqs-queue-attribute-refusal-precedence#task#4/#7).

Related but NOT covering these: the open issues 20261229T113334Z-sqs-queue-policy-limits-and-stored-policy-document.md (queue-policy limits) and 20261229T125556Z-sqs-8-causes-invalidaddress-names-the-public-endpoint.md (cause 3 there covers an unknown RedrivePolicy KEY being accepted, not the precedence between attributes) — neither owns any of the four replay keys above.

## Evidence
Cause 1 — sqs-attribute-refusal-precedence-in-both-key-orders#task#5, SetQueueAttributes, expected 400 / got 400: $.message value_mismatch — expected "Invalid value for the parameter RedriveAllowPolicy. Reason: Amazon SQS can't create the redrive allow policy, as it’s in an unsupported format.", got 'Invalid value for the parameter RedrivePolicy. Reason: Redrive policy is not a valid JSON map.' (24 affected steps).

Cause 2 — sqs-attribute-refusal-precedence-in-both-key-orders#task#14, SetQueueAttributes, expected 400 / got 400: $.__type expected 'com.amazonaws.sqs#InvalidAttributeValue', got 'com.amazonaws.sqs#InvalidAttributeName'; $.message expected 'Invalid value for the parameter ReceiveMessageWaitTimeSeconds.', got 'Unknown Attribute Bogus.'; $headers.x-amzn-query-error expected 'InvalidAttributeValue;Sender', got 'InvalidAttributeName;Sender' (20 affected steps).

Cause 3 — sqs-attribute-refusal-precedence-in-both-key-orders#task#15, CreateQueue, expected 400 / got 400: $.message expected 'Invalid value for the parameter DelaySeconds.', got 'Invalid value for the parameter VisibilityTimeout.' (6 affected steps).

Cause 4 — sqs-create-queue-refusal-precedence-malformed-values#task#2, CreateQueue, expected 400 / got 400: $.__type expected 'com.amazonaws.sqs#InvalidAttributeValue', got 'com.amazonaws.sqs#InvalidAttributeName'; $.message expected 'Invalid value for the parameter DelaySeconds.', got 'Unknown Attribute Theta.'; $headers.x-amzn-query-error expected 'InvalidAttributeValue;Sender', got 'InvalidAttributeName;Sender' (9 affected steps).

Model basis: Smithy com.amazonaws.sqs#AmazonSQS — CreateQueue and SetQueueAttributes both declare InvalidAttributeName and InvalidAttributeValue (client errors, HTTP 400, httpErrorDefaulted); the model states no evaluation order, so the ordering requirement is recorded behavior only.

## Steps to Reproduce
Replay the wire corpus (replay_wire_corpus) and inspect these steps:

Cause 1: SetQueueAttributes on an existing standard queue with Attributes carrying BOTH a malformed RedrivePolicy and a malformed RedriveAllowPolicy (in either key order — the fixture sends both orders); read $.message. Expected: 'Invalid value for the parameter RedriveAllowPolicy. Reason: Amazon SQS can't create the redrive allow policy, as it’s in an unsupported format.' Fixture sqs-attribute-refusal-precedence-in-both-key-orders, step task#5.

Cause 2: SetQueueAttributes with Attributes containing an unrecognised attribute name (e.g. 'Bogus') AND a recognised attribute with an out-of-range value (e.g. ReceiveMessageWaitTimeSeconds); read $.__type, $.message and the x-amzn-query-error header. Expected InvalidAttributeValue naming ReceiveMessageWaitTimeSeconds. Fixture sqs-attribute-refusal-precedence-in-both-key-orders, step task#14.

Cause 3: CreateQueue with Attributes carrying out-of-range values for several known attributes (DelaySeconds and VisibilityTimeout); read $.message. Expected 'Invalid value for the parameter DelaySeconds.' Fixture sqs-attribute-refusal-precedence-in-both-key-orders, step task#15.

Cause 4: CreateQueue with Attributes containing an unrecognised name (e.g. 'Theta') AND a malformed DelaySeconds; read $.__type, $.message and x-amzn-query-error. Expected InvalidAttributeValue / 'Invalid value for the parameter DelaySeconds.' Fixture sqs-create-queue-refusal-precedence-malformed-values, step task#2.

## Resolution

All four numbered causes are CLOSED: every step this report cites as evidence now replays clean, and the whole of the fixture the four were found in (sqs-attribute-refusal-precedence-in-both-key-orders) and of sqs-create-queue-refusal-precedence-malformed-values passes.

`state::validate_attributes` (services/service-com-amazonaws-sqs-amazonsqs/src/state/refusals.rs) no longer ranks a map's faults by one class order with a published attribute list as the tie-break. It reads the answer off the WALK each call makes over the map (`state::refusals::fault_stage`):

- both calls judge a value the attribute's published value SET does not hold ahead of every other entry, and the one change no queue admits (the queue-type designator on a queue that carries it) after all of them;
- a WRITE walks the entries it is about to store in the order the REQUEST wrote them, so two faults standing in one step are answered for the one written first; an attribute that applies only to the FIFO kind of queue, then a value below the smallest its attribute takes, then the DEAD-LETTER policy's document (judged where the dead-letter link is judged) stand in later steps and are answered however early they were written;
- a CREATE walks the attribute set the queue is to be built from in a FIXED order — a value above the largest its attribute takes, then text no number of that attribute's form could be read in, then a name the call does not have, then the forms it read no value in at all, then a value below the smallest — with the attribute whose name comes first inside one step, so a create answers the same attribute in any key order.

An unreadable document is now its own fault class, and the dead-letter policy's document a class of its own again, which is what cause 1 turns on; the error CLASS causes 2 and 4 report follows from the step the walk reaches first rather than from an unknown-name check that ran ahead of value validation.

RESIDUAL, documented rather than fitted: 51 of the 59 originally diverging steps still differ, and the six `Issue-Key` lines therefore still read `still_failing`. Those steps are mutually contradictory under ANY walk the emulator can express — two recorded writes whose entries fall in the same steps are answered for different attributes (one for an unrecognised key written last, one for a value with an unrecognised key written last), and one recorded create answers an unreadable DelaySeconds beside an above-maximum KmsDataKeyReusePeriodSeconds while another, adding only further entries, answers the encryption period — so no order of the classes, no order of the attribute names and no reading of the request's sequence (first or last) answers both members of either pair. Anyone re-opening this area should start from those four maps.
