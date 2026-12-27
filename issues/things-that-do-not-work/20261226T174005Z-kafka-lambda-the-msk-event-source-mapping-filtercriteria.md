Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest
Issue-Key: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: ac5daff216e8df6105dc355bdbd1e1252deca9f7

# kafka__lambda: the MSK event-source-mapping FilterCriteria contract reaches no verdict — no record is ever delivered to the function and a cleared filter never releases the rest

> _Note: this issue was identified against the code base at commit `ac5daff216e8df6105dc355bdbd1e1252deca9f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping / UpdateEventSourceMapping (MSK source, FilterCriteria)

## Description
Cause 1 of 1: the scenario proving that an MSK event-source mapping's FilterCriteria delivers only matching records, and that clearing the criteria releases the rest, reaches no verdict against this emulator — it runs to the suite's per-check cap with nothing delivered.

Note: the open issue 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md describes the same MSK→Lambda delivery surface, but the replay suite did not report this check as owned by it, so this failure is filed separately rather than dropped; a fixer should treat that issue as related.

AWS: recorded behavior only. Lambda's Kafka event filtering matches the record VALUE parsed as JSON; a record that does not satisfy any filter is discarded, yet its offset is still committed, so the consumer group advances past it. UpdateEventSourceMapping with FilterCriteria={} (an empty criteria object) is the documented way to clear the criteria, after which every subsequent record is delivered; UpdateEventSourceMapping with FilterCriteria={"Filters": []} is accepted but discards every record, because an OR over zero filters is never satisfied. The update is asynchronous, so a record produced immediately after it may still be judged by the old filter.

Emulator: the check makes no progress and is killed — "Error: Check timed out after 60.0s". Nothing is delivered to the function and no committed offset advances, so neither the matching-record delivery, the discarded-but-committed offset, nor the post-clear release is ever observable.

Why: a client cannot verify that filtering on an MSK source drops the right records and keeps the stream advancing, nor that clearing the filter restores delivery. A mapping that never delivers at all is indistinguishable, from the caller's side, from a filter that matches nothing — so a misconfigured filter and a broken source look identical and neither can be diagnosed.

Fix: the MSK event-source-mapping poller/delivery path — records read from the Kafka topic must be evaluated against FilterCriteria against the parsed record value, non-matching records must have their offsets committed, matching records must be delivered to the target function, and an UpdateEventSourceMapping that clears FilterCriteria must take effect so subsequent records are delivered.

Traces: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest.

## Evidence
Expected: with FilterCriteria set, only records whose JSON-parsed value satisfies a filter reach the function, while discarded records' offsets are still committed; after UpdateEventSourceMapping(FilterCriteria={}) every later record is delivered.
Actual: [mismatch] kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest — "Error: Check timed out after 60.0s". No record was delivered and no committed offset advanced, so none of the three properties was observable.

## Steps to Reproduce
1. Create an MSK cluster reachable on the SASL/IAM listener (port 9098) and a topic on it, plus a Lambda function that records each received record.
2. CreateEventSourceMapping(EventSourceArn=<cluster arn>, Topics=[<topic>], FunctionName=<fn>, FilterCriteria={"Filters":[{"Pattern": <pattern matching some record values>}]}).
3. Produce a mix of matching and non-matching records to the topic.
4. Observe which records reach the function and whether the consumer group's committed offset advances past the discarded ones.
5. UpdateEventSourceMapping(FilterCriteria={}) to clear the criteria, produce more records, and observe whether they are now delivered.
6. Observe that nothing is delivered at any stage and the check is killed at the 60 s cap.
