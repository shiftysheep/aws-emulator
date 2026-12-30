Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__resourcegroupstaggingapi.tag-change-on-resource-event-reaches-the-rule-queue-with-the-changed-key-and-all-tags
Issue-Key: events__resourcegroupstaggingapi.tag-change-on-resource-event-reaches-the-rule-queue-with-the-changed-key-and-all-tags|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# events__resourcegroupstaggingapi: no 'Tag Change on Resource' event is published to the EventBridge default bus

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Cause 1 of 1: a tag write publishes no tag-change event.
AWS: recorded behavior only — tagging or untagging a resource publishes an event on the EventBridge default bus from source `aws.tag` with detail-type `Tag Change on Resource`, whose detail names the changed tag keys and the resource's full tag set after the change, so a default-bus rule filtered on that detail-type delivers it to its target.
Emulator: the tag write succeeds, but the rule's queue holds nothing — the check's trigger phase retagged three times and the queue held 0 messages with no detail at all.
Why: a client that enforces tagging policy or reacts to tag changes through EventBridge never fires, and the changed-key/all-tags detail of the `aws.tag` source cannot be observed at all.
Fix: the resourcegroupstaggingapi TagResources/UntagResources handlers (and whatever per-service tag writes share that path) — publish the `Tag Change on Resource` event to the EventBridge default bus.
Traces: events__resourcegroupstaggingapi.tag-change-on-resource-event-reaches-the-rule-queue-with-the-changed-key-and-all-tags

## Evidence
Expected: a `Tag Change on Resource` event from source `aws.tag` at the rule's queue, carrying the changed key and the resource's complete tag set.
Actual: `AssertionError: [phase 2/3 trigger] no 'Tag Change on Resource' event for this run reached the queue after 3 trigger(s); it held 0 message(s) of [], the last with detail []`.

## Steps to Reproduce
1. Create an SQS queue with a policy allowing events.amazonaws.com and a default-bus EventBridge rule with pattern {"source":["aws.tag"],"detail-type":["Tag Change on Resource"]} targeting it.
2. Tag a resource via resourcegroupstaggingapi TagResources (then change one key).
3. Poll the queue — expect a `Tag Change on Resource` event naming the changed key and all tags; observe the queue stays empty.
