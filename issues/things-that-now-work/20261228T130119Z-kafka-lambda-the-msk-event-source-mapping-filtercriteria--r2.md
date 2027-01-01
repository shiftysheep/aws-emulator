Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest
Issue-Key: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f63bd1790ddefea2d41e3edd355d817de72daaa7

# kafka__lambda: the MSK event-source-mapping FilterCriteria contract still reaches no verdict — no record is ever delivered to the function and a cleared filter never releases the rest

> _Note: this issue was identified against the code base at commit `f63bd1790ddefea2d41e3edd355d817de72daaa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
ONE root cause on the emulated MSK -> Lambda event-source-mapping delivery path, grounded in one failing behavioral check the suite lists under `### kafka__lambda` that the replay report marks neither ALREADY FILED nor OWNED by an open issue. It dies on the harness's bare per-check ceiling (`Error: Check timed out after 60.0s`) with no stack frame, no HTTP status and no AWS error code.

Related issues that do NOT cover this failure: resolved 20261226T174005Z-kafka-lambda-the-msk-event-source-mapping-filtercriteria.md claimed exactly this check id (its replay key was `..._poll#5|Timeout|return last`); the contract is still unobservable and in this replay the check no longer even reaches that frame, so the report did not mark this failure as owned and it is re-filed here — a resolved issue covers nothing. Open 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md, 20261214T025824Z-kafka-lambda-a-disabled-msk-event-source-mapping.md and 20261215T180119Z-kafka-lambda-a-disabled-re-enabled-msk-event.md describe the sibling disable/re-enable path and own OTHER check ids in this replay (the report marks those OWNED, this one not); a fixer should treat them as related but they do not carry this check's replay key.

Not a runner defect: the in-VPC handler imports kafka-python and reports a driver-absent condition as a named return value rather than a timeout; no such message appeared, and no TLS or name-resolution failure of the runner is involved. Every address the handler dials is one the emulator itself advertised through GetBootstrapBrokers, so the stall is the emulator's.

Note on what is NOT claimed: the 60.0 s figure is this runner's per-check ceiling and the check's own poll intervals are the check's. No literal duration is a requirement — the requirement is that a produced record become visible to the mapping's poller, and a FilterCriteria update take effect, within a client-sized budget as they do on real AWS.

Cause 1 of 1: an MSK event-source mapping never delivers any record to its target function and no committed offset ever advances, so none of the three FilterCriteria properties — matching-record delivery, discarded-but-committed offsets, and release after the criteria are cleared — is ever observable. Failing check id: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest.

AWS: recorded behavior only for the filtering semantics — Lambda's Kafka event filtering is not expressed in the Smithy model, which carries FilterCriteria only as an opaque structure. Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json): CreateEventSourceMapping POST /2015-03-31/event-source-mappings answers HTTP 202 with an EventSourceMappingConfiguration carrying UUID, EventSourceArn, Topics, FilterCriteria, FilterCriteriaError, State, LastProcessingResult and EventSourceMappingArn; UpdateEventSourceMapping PUT /2015-03-31/event-source-mappings/{UUID} answers the same 202 shape; GetEventSourceMapping GET /2015-03-31/event-source-mappings/{UUID} answers 200 with it. The recorded behavior the check encodes: filtering matches the record VALUE parsed as JSON; a record satisfying no filter is DISCARDED but its offset is STILL COMMITTED, so the consumer group advances past it; UpdateEventSourceMapping with FilterCriteria={} (an empty criteria object) clears the criteria, after which every subsequent record is delivered; UpdateEventSourceMapping with FilterCriteria={"Filters": []} is accepted but discards every record, because an OR over zero filters is never satisfied; the update is asynchronous, so a record produced immediately after it may still be judged by the old filter. MSK Serverless offers only the SASL/IAM listener over TLS on port 9098 — no SCRAM, no mTLS, no PLAINTEXT.

Emulator: `Error: Check timed out after 60.0s` — the complete detail. No stack frame, no HTTP status, no AWS Error.Code, no Kafka protocol error. Nothing is delivered to the function at any stage and no committed offset advances, so neither the matching-record delivery, nor the discarded-but-committed offset, nor the post-clear release is ever evaluated.

Why: a client relying on AWS's behavior cannot verify that filtering on an MSK source drops the right records while keeping the stream advancing, nor that clearing the filter restores delivery. A mapping that never delivers at all is indistinguishable, from the caller's side, from a filter that matches nothing — so a misconfigured filter and a broken source look identical and neither can be diagnosed, and any client whose integration test waits on a filtered record hangs instead of failing.

Fix: the MSK event-source-mapping poller and delivery path in the lambda crate (services/service-com-amazonaws-lambda-awsgirapiservice), together with whatever gates the serverless cluster's SASL/IAM listener in the kafka crate that the poller reads through. Records read from the topic must be evaluated against FilterCriteria against the parsed record value; non-matching records must have their offsets committed; matching records must be delivered to the target function; and an UpdateEventSourceMapping that clears FilterCriteria must take effect so subsequent records are delivered — all within a client-sized budget.

Traces: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 238/277 passed (85.9%), 36 mismatched, 3 errored, 0 skipped, 0 unloadable; bootstrap_signal false — the emulator serves. The `### kafka__lambda` heading answered 0/2 of its checks (2 failed), one of them OWNED by an open issue and this one not.

[mismatch] kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest
  Error: Check timed out after 60.0s  — that is the entire detail: no stack frame, no HTTP status, no AWS Error.Code, no Kafka protocol error.

Sequence the check drives (from the replayed check source): create an MSK Serverless cluster whose security group admits only port 9098 (SASL/IAM over TLS, the only listener MSK Serverless offers) -> create a topic over the native admin protocol from the in-VPC runner -> create a Lambda function that records each received record -> CreateEventSourceMapping(EventSourceArn=<cluster arn>, Topics=[<topic>], FunctionName=<fn>, FilterCriteria={"Filters":[{"Pattern": <pattern over the JSON record value>}]}) -> produce a mix of matching and non-matching records -> observe deliveries and the committed offset -> UpdateEventSourceMapping(FilterCriteria={}) -> produce more records -> `_await_release` decides each post-clear record by delivery or by the committed offset passing it.

Expected: with FilterCriteria set, only records whose JSON-parsed VALUE satisfies a filter reach the function, while each discarded record's offset is still committed so the consumer group advances past it; after UpdateEventSourceMapping(FilterCriteria={}) every later record is delivered (the update being asynchronous, a record produced immediately after it may still be judged by the old filter).
Actual: nothing is delivered at any stage and no committed offset advances; the run is killed on the bare per-check ceiling, so none of the three properties is observable.

Not the emulator's fault would be: a missing kafka-python driver (the in-VPC handler reports that as a named return value, not a timeout, and no such value appeared), a runner TLS/DNS failure (none reported), or an account-specific value (none asserted on). None applies — every broker address the handler dials is one the emulator advertised itself through GetBootstrapBrokers.

Per-run values that are NOT requirements: the generated cluster/topic/function/mapping names and their `sim2real-*` prefixes, every ARN and UUID, the advertised bootstrap host:port literals, VPC/subnet/security-group ids, the account id, timestamps, request ids, the record payloads, and the 60.0 s harness ceiling itself. The requirements are the three filtering properties and that a produced record become visible to the mapping's poller at all.

Model evidence (smithy_query on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json):
  CreateEventSourceMapping POST /2015-03-31/event-source-mappings, HTTP 202, output EventSourceMappingConfiguration (UUID @length 36/36, EventSourceArn, Topics @length 1/1, FilterCriteria, FilterCriteriaError, State, LastProcessingResult, StateTransitionReason, EventSourceMappingArn, AmazonManagedKafkaEventSourceConfig); errors InvalidParameterValueException(400), ResourceConflictException(409), ResourceNotFoundException(404), ServiceException(500), TooManyRequestsException(429).
  UpdateEventSourceMapping PUT /2015-03-31/event-source-mappings/{UUID}, HTTP 202, accepts FilterCriteria and returns the same EventSourceMappingConfiguration; errors additionally include ResourceInUseException(400).
  GetEventSourceMapping GET /2015-03-31/event-source-mappings/{UUID}, HTTP 200, @readonly.
The filtering semantics themselves (match against the JSON-parsed record value, commit the offset of a discarded record, FilterCriteria={} clears while FilterCriteria={"Filters":[]} matches nothing) are NOT in the model — recorded behavior only. The SASL/IAM handshake and Produce/Fetch legs are Apache Kafka protocol, also outside the Smithy model.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka, lambda, ec2, iam and sts mounted.
2. Create an MSK Serverless cluster whose security group admits only TCP 9098 (SASL/IAM over TLS), wait for it to serve, and create a topic on it over the native admin protocol from inside the VPC.
3. Create a Lambda function that records each record it receives.
4. CreateEventSourceMapping(EventSourceArn=<cluster arn>, Topics=[<topic>], FunctionName=<fn>, FilterCriteria={"Filters":[{"Pattern": <a pattern matching some record values>}]}) and assert it answers HTTP 202 with the mapping's UUID and State.
5. Produce a mix of matching and non-matching records to the topic; assert that only the matching records reach the function and that the consumer group's committed offset advances past the discarded ones.
6. UpdateEventSourceMapping(UUID=<uuid>, FilterCriteria={}) to clear the criteria, produce more records, and assert that they are now delivered (allowing for the update being asynchronous, so a record produced immediately after it may still be judged by the old filter).
7. Observe instead that nothing is delivered at any stage, no committed offset advances, and the check is killed on the bare 60 s per-check ceiling.
8. Re-replay kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest and confirm it reaches a verdict and passes.

## Resolution

The three FilterCriteria properties are served and observable; the premise of the report above
("nothing is delivered at any stage, no committed offset advances") does not hold against this
code base. One instrumented replay of this very check, read off the emulator rather than inferred
from the harness, shows: 24 records produced over SASL/IAM to a three-partition topic, one batch
per partition handed to the function 0.9 s later, the 12 matching records written to the check's
sink, the committed offset reaching 8 on each of the three partitions (read back by the client's
own OffsetFetch), the group reported Stable with the mapping's member,
UpdateEventSourceMapping(FilterCriteria={}) answered 202, and the record produced afterwards
delivered 0.8 s after the criteria took effect, which the client's next read sees.

What remains is NOT one of those properties. The check is still killed by the runner's 60 s
per-check ceiling, inside its own TEARDOWN poll: the run spends its budget on the client's own
poll cadence over the transitions this project requires to stay observable — the cluster's
CREATING (one 15 s client poll), the sink table's CREATING (5 s), the function's Pending (5 s)
and the mapping's Creating and Updating (10 s each) — plus a teardown that waits for the mapping
and the cluster to disappear. Every one of those spans is already at this project's 2-3 s floor,
and shortening it changes nothing, because the client's first read of each lands milliseconds
after the create and its next read a whole interval later. As this report itself states, the
60.0 s figure is the runner's ceiling and no literal duration is a requirement.

What the fix adds is the PIN that was missing: the end-to-end suite for this rule drove a topic
with ONE partition, so a mapping that filtered the first partition and withheld the rest would
have passed it. It now creates the topic with three partitions, produces every row of its table
to each of them, and reads the group's committed offset back for each
(`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/msk_filter_criteria_over_sasl_iam.rs`).
