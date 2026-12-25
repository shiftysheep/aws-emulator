Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# cloudtrail: PutEvents is never logged as a data event for the event bus a data-resource selector names

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: a trail whose advanced event selector names an EventBridge bus as a data resource delivers no PutEvents data event for that bus.

AWS: a trail with an advanced event selector of type `AWS::Events::EventBus` scoped to a bus ARN records each `PutEvents` call against that bus as a DATA event in the trail's S3 bucket (gzipped CloudTrail JSON under the trail prefix), while PutEvents against a bus the selector does not name is withheld. Recorded behaviour: the replay observed exactly one PutEvents record reach the bucket (the control/unselected case), and expected a second — the data event for the bus the selector names — to appear once the selector was put in place.

Emulator: after the selector naming the bus is applied, no PutEvents data event for that bus ever reaches the trail bucket; the check polls for the full delivery budget and sees only the 1 PutEvents record it already had.

Why: a client that audits data-plane activity on an event bus through CloudTrail sees nothing — the selector appears accepted but changes no delivery, so the audit trail silently under-reports every PutEvents against the selected bus.

Fix: the CloudTrail delivery path for advanced event selectors of resource type AWS::Events::EventBus — PutEvents against a selected bus must be emitted as a data event into the trail's S3 destination.

Traces: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

## Evidence
Expected: once the trail's advanced event selector names the bus, a PutEvents data event for THAT bus is delivered to the trail bucket (so two PutEvents records total: the pre-selector control and the selected bus).
Actual: AssertionError: "no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen" (check line 226, polled from line 272) — the delivery budget (_DELIVERY_BUDGET_S = 1500s, 8 propagation tries, resends every 60s) was fully consumed with no additional record.

## Steps to Reproduce
1. Create an S3 bucket with a CloudTrail-writable policy and a trail writing to it.
2. PutEventSelectors/advanced event selectors with eventCategory=Data and resources.type=AWS::Events::EventBus scoped to a specific bus ARN.
3. PutEvents against that bus (and against another bus as a control), repeatedly over the delivery window.
4. List and gunzip the trail objects: no PutEvents data event for the selected bus is present.
