Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: 311fedcd6186988f3967b19a2454ef8277d39615

# cloudtrail__events__s3: PutEvents data events reach the trail bucket too late to grade a selector change — the first delivery consumes the whole delivery budget and the widened selector is never observed

> _Note: this issue was identified against the code base at commit `311fedcd6186988f3967b19a2454ef8277d39615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Cause 1 of 1: with an advanced event selector naming one event bus, the trail's PutEvents data-event log files reach the destination bucket only after the check's entire delivery budget is spent, so when the selector is widened to the second bus no further delivery can be read and the data-event-after-widening assertion is reached with a negative budget. Failing check: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

AWS: recorded behavior only — the recording has a trail with an AdvancedEventSelector on resources.ARN deliver, to the trail bucket, a PutEvents record with eventSource 'events.amazonaws.com', eventCategory 'Data', managementEvent false and an AWS::Events::EventBus resource for the named bus, withholding records for the bus the selector omits; after PutEventSelectors widens the selector to both buses, PutEvents to the formerly omitted bus is delivered as a data event too. The requirement is that each delivery becomes observable within the trail's ordinary delivery window, not any particular latency figure.

Emulator: the first phase does produce exactly one PutEvents record, but only after the whole budget has elapsed; the second phase then runs with budget 'within -60s' and raises immediately — 'AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen'. So no delivery is ever seen for a bus a widened selector names, and the 'withheld while omitted / delivered once named' contract is left ungraded.

Why: a client that widens a trail's data-event selector cannot tell whether the change took effect — events for the newly named bus never show up inside any window a caller would wait, which is indistinguishable from the selector being ignored.

Fix: the cloudtrail trail delivery path for EventBridge PutEvents data events (the log-file delivery that writes records for a selector-named bus into the destination bucket, and its re-evaluation after PutEventSelectors), so a delivery after a selector change becomes readable in the same window as the first one.

Traces: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

## Evidence
Expected: while the selector names only bus A, PutEvents to A is delivered to the trail bucket as a data event (eventSource 'events.amazonaws.com', eventCategory 'Data', managementEvent false, resources type AWS::Events::EventBus, recipientAccountId the caller's) and PutEvents to bus B is withheld; after PutEventSelectors names both buses, a subsequent PutEvents to B is delivered as a data event too, with no record for B dated before the widening.
Actual: 'AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen' — the one record that arrived consumed the whole delivery budget, leaving the widened-selector phase a negative window, so the post-widening delivery is never observed.

## Steps to Reproduce
1. Create two event buses and a logging trail with an AdvancedEventSelector on resources.ARN naming only bus A; StartLogging.
2. PutEvents to both buses each minute and read new log files from the trail bucket until a PutEvents data event for bus A appears.
3. PutEventSelectors widening the selector to both ARNs, then PutEvents to bus B and keep reading new log files.
Observed: step 2's record only appears after the whole delivery budget has elapsed and step 3 never observes any PutEvents record for bus B.
