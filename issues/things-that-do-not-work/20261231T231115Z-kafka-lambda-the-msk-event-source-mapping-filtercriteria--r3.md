Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest
Issue-Key: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: edcf8e6c84c95973629e17fa23e50107e6d39f0b

# kafka__lambda: the MSK event-source-mapping FilterCriteria delivery/clear contract reaches no verdict — the MSK->Lambda poller delivers nothing inside the check's budget

> _Note: this issue was identified against the code base at commit `edcf8e6c84c95973629e17fa23e50107e6d39f0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: an MSK (Amazon MSK) event source mapping attached to a Lambda function never delivers a record, so the FilterCriteria contract — only matching record values are delivered, a discarded record's offset is still committed, and clearing FilterCriteria releases the rest — can never be observed. The check is killed with its whole budget spent and reaches no verdict at all; kafka__lambda is 0/2 in this run.

AWS: recorded behavior only (the Smithy model for lambda CreateEventSourceMapping/UpdateEventSourceMapping types FilterCriteria and the MSK self-managed/managed source, but the delivery semantics are documented prose, not modelled). The recording shows: records produced to the MSK topic over SASL/IAM on port 9098 are polled by the mapping; a record whose VALUE, parsed as JSON, matches a filter is delivered to the handler and a non-matching record is discarded with its offset still committed; UpdateEventSourceMapping with FilterCriteria={"Filters": []} is accepted but discards every record, while an empty FilterCriteria object clears the criteria and the following records are delivered (or their committed offset passes them). Every one of those facts needs at least one delivered record to be judged.

Emulator: nothing is delivered. The check produces to the cluster and then polls for a delivery (and for the committed offset to advance) until it is killed: "Check timed out after 60.0s". No assertion in the check body was ever reached, so the MSK->Lambda poller is not observed doing any work.

Why: a client that wires an MSK topic to a Lambda function through an event source mapping gets a mapping that reports as created but never invokes the function, so no Kafka-driven workload runs and no filter behaviour (deliver/discard/clear) can be relied on.

Fix: the MSK event-source-mapping poller that bridges the kafka data plane to lambda invocation — the delivery path itself, then FilterCriteria evaluation against the record value and offset commit for discarded records.

Related open issue: 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md describes both kafka__lambda delivery contracts, and the suite attributes only the sibling check (kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records) to it; this check's replay key is carried by no open issue, so it is filed here.

Traces: failing check kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest (verdict: mismatch).

## Evidence
Expected (AWS, recorded): with a FilterCriteria set on the MSK event source mapping, only the records whose JSON value matches a filter reach the handler; non-matching records are discarded but their offsets are committed; after the criteria are cleared with an empty FilterCriteria object the remaining records are delivered or passed by the advanced committed offset.

Actual (emulator): no record is ever delivered and no offset advance is observed. The check is killed with "Error: Check timed out after 60.0s" having reached none of its assertions, so the mapping's delivery, discard and clear behaviour are all unobservable. Service pass rate: kafka__lambda 0/2 (0%).

## Steps to Reproduce
1. Create an MSK cluster reachable over SASL/IAM on port 9098 and a topic on it.
2. Create a Lambda function and a kafka event source mapping for the topic with FilterCriteria matching one record value.
3. Produce one matching and one non-matching record; observe the handler is never invoked and the consumer group's committed offset never advances.
4. Call UpdateEventSourceMapping with an empty FilterCriteria object and produce another record; observe it is not delivered either.
5. Replay check kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest.
