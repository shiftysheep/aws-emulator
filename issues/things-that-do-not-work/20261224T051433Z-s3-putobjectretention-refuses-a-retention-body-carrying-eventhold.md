Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.put-object-retention-event-hold-duration-past-its-maximum-rejected s3.put-object-retention-event-hold-reads-back-and-release-fixes-the-retain-until-date
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObjectRetention|MalformedXML
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1d1556aec050585cce7b25191e4f2a43beb1aa71

# s3: PutObjectRetention refuses a Retention body carrying EventHold / EventHoldDuration with MalformedXML, so the whole Object Lock event-hold surface is unreachable

> _Note: this issue was identified against the code base at commit `1d1556aec050585cce7b25191e4f2a43beb1aa71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObjectRetention

## Description
Cause 1 of 1: PutObjectRetention rejects the modelled event-hold members of ObjectLockRetention as malformed XML.

AWS: Smithy (com.amazonaws.s3) models PutObjectRetention's httpPayload member `Retention` as `ObjectLockRetention`, whose members are `Mode` (ObjectLockRetentionMode), `RetainUntilDate` (Date, date-time), `EventHold` (ObjectLockEventHold, values ON|OFF — "Set to ON to enable an event hold or OFF to disable it") and `EventHoldDuration` (structure EventHoldDuration with `Days` — "minimum value is 1 and the maximum value is 36,500" — and `Years` — "minimum value is 1 and the maximum value is 100"). A PUT /{Bucket}/{Key+}?retention whose body is <Retention><Mode>GOVERNANCE</Mode><EventHold>ON</EventHold><EventHoldDuration><Days>2</Days></EventHoldDuration></Retention> is therefore a well-formed, schema-valid request and is accepted with HTTP 200; GetObjectRetention reads the same members back and HeadObject reports them as x-amz-object-lock-event-hold / x-amz-object-lock-event-hold-duration-days (ObjectLockEventHold, ObjectLockEventHoldDurationDays, ObjectLockEventHoldDurationYears). Over the documented limits (Days 36501, Years 101) AWS refuses with HTTP 400 InvalidArgument and the sentences "Event hold duration must be at most 36500 days." and "Event hold duration must be at most 100 years." — the whole sentence is fixed text apart from the limit, which is the modelled maximum for the unit named in the request (Days -> 36500, Years -> 100) — and the stored duration is left as it was. Reference: https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-lock-configure.html

Emulator: every PutObjectRetention whose Retention carries EventHold (with or without EventHoldDuration, on both the hold-on and hold-off forms) is refused with HTTP 400 `MalformedXML` and the message "The XML you provided was not well-formed or did not validate against our published schema". The request body validates against the published schema, so the refusal is wrong for any value of the member.

Why: a client that sets or releases an Object Lock event hold cannot do so at all. The refusal code and message also misdiagnose the request as malformed rather than naming a value problem, so an SDK caller gets no actionable error; and because the put never lands, nothing downstream of it can be reached — the read-back of Mode/EventHold/EventHoldDuration through GetObjectRetention and HeadObject, the RetainUntilDate that follows the clock while the hold is ON and freezes at release time plus the duration, and the InvalidArgument refusals one unit past each documented maximum. All of these become observable only once the put is accepted, and all are requirements of the same surface.

Fix: the PutObjectRetention handler's ObjectLockRetention payload deserializer (the XML body parser must accept the modelled EventHold and EventHoldDuration members instead of failing the whole document), plus the matching per-object Object Lock state and the GetObjectRetention / HeadObject serializers that read it back, and the EventHoldDuration range validation that must answer InvalidArgument with the sentences above.

Traces: s3.put-object-retention-event-hold-duration-past-its-maximum-rejected, s3.put-object-retention-event-hold-reads-back-and-release-fixes-the-retain-until-date (both die on the first PutObjectRetention that names an event hold).

## Evidence
Both checks fail on their first PutObjectRetention:

botocore.exceptions.ClientError: An error occurred (MalformedXML) when calling the PutObjectRetention operation: The XML you provided was not well-formed or did not validate against our published schema

Request (from the check):
  put_object_retention(Bucket=<object-lock bucket>, Key="contract.txt", VersionId=<version>,
                      Retention={"Mode": "GOVERNANCE", "EventHold": "ON",
                                 "EventHoldDuration": {"Days": 2}})
  put_object_retention(..., Retention={"Mode": "GOVERNANCE", "EventHold": "ON", "EventHoldDuration": {"Years": 1}})
  put_object_retention(..., Retention={"Mode": "GOVERNANCE", "EventHold": "OFF"})

Expected: HTTP 200 (PutObjectRetentionOutput), then
  GetObjectRetention -> Retention{Mode: GOVERNANCE, EventHold: ON, EventHoldDuration: {Days: 2}, RetainUntilDate: <read time + 2 days>}
  HeadObject -> ObjectLockMode GOVERNANCE, ObjectLockEventHold ON, ObjectLockEventHoldDurationDays 2
  (Years form) HeadObject -> ObjectLockEventHoldDurationYears 1, ObjectLockEventHoldDurationDays absent
  one unit past the maximum -> HTTP 400 InvalidArgument "Event hold duration must be at most 36500 days." / "Event hold duration must be at most 100 years.", stored duration unchanged
Actual: HTTP 400 MalformedXML "The XML you provided was not well-formed or did not validate against our published schema" for every one of them.

Smithy citation: PutObjectRetention.Retention -> ObjectLockRetention{Mode, RetainUntilDate, EventHold, EventHoldDuration}; ObjectLockEventHold values [ON, OFF]; EventHoldDuration{Days (max 36,500 per doc), Years (max 100 per doc)}.

## Steps to Reproduce
1. CreateBucket with ObjectLockEnabledForBucket=true (plus CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. PutObject a small body and keep its VersionId.
3. PutObjectRetention(Bucket, Key, VersionId, Retention={"Mode": "GOVERNANCE", "EventHold": "ON", "EventHoldDuration": {"Days": 2}}).
   Observed: HTTP 400 MalformedXML. Expected: HTTP 200.
4. Repeat step 3 with {"Years": 1}, and with Retention={"Mode": "GOVERNANCE", "EventHold": "OFF"} — same refusal.
5. Once accepted, GetObjectRetention and HeadObject must report the hold and its duration, and PutObjectRetention with {"Days": 36501} / {"Years": 101} must answer 400 InvalidArgument with "Event hold duration must be at most 36500 days." / "Event hold duration must be at most 100 years." while leaving the stored duration untouched.
