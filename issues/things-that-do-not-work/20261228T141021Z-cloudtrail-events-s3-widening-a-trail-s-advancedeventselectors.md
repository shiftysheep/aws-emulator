Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: 9b71088c39e5d60d07e0bf55546c1d50f495458c

# cloudtrail__events__s3: widening a trail's AdvancedEventSelectors to a second event bus never takes effect — PutEvents to the newly named bus is never delivered as a data event

> _Note: this issue was identified against the code base at commit `9b71088c39e5d60d07e0bf55546c1d50f495458c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
This issue carries 1 root cause.

Why this is not already covered: the suite marks this check neither ALREADY FILED nor OWNED. The nearest open issue, 20261211T122626Z-cloudtrail-s3-a-logging-trail-with-an-aws--r4.md, is a different defect: there NO data-event log file is observable at all for AWS::S3::Object selectors. Here the EventBridge data-event path demonstrably works — a log file is delivered and a PutEvents record naming the first selected bus is found, and every downstream assertion on it (eventSource, eventCategory, managementEvent, resources.type, recipientAccountId) passes. What fails is the SECOND, widened selector. The open cloudtrail__cognito-identity issues (…-2cd05f.md etc.) are likewise "no log object at all" and do not cover this. No call in this scenario is refused, so this is a live filtering/convergence defect, not a reopened refusal.

Cause 1 of 1: after a logging trail's AdvancedEventSelectors are replaced by a second PutEventSelectors call that names an additional resources.ARN (a second event bus), the emulator stores and reads back the widened selector but never evaluates it for subsequent events: PutEvents calls to the newly named bus produce no data-event record in the trail bucket, while the bus named by the ORIGINAL selector was delivered promptly (within the first read after the call). The total PutEvents record count in the trail bucket stays at 1 for the whole run. Failing check id for this cause: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

AWS: Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101) — PutEventSelectors(TrailName required; EventSelectors | AdvancedEventSelectors) -> TrailARN + the stored selectors, idempotent, errors InvalidEventSelectorsException (400 InvalidEventSelectors), TrailNotFoundException (404 TrailNotFound), ConflictException (409), InvalidHomeRegionException (400 InvalidHomeRegion); GetEventSelectors -> the stored AdvancedEventSelectors. The model defines AdvancedFieldSelector as Field plus Equals/StartsWith/EndsWith/NotEquals/NotStartsWith/NotEndsWith. PutEventSelectors REPLACES the trail's selector set — there is no merge and no versioning — so the set in force for events recorded after the call is the set the last successful call stored, which is exactly what GetEventSelectors returns. The delivery/filtering contract itself is recorded behavior only (https://docs.aws.amazon.com/eventbridge/latest/userguide/logging-using-cloudtrail.html, CloudTrail data-event filtering): with a selector of [{Field: eventCategory, Equals: [Data]}, {Field: resources.type, Equals: [AWS::Events::EventBus]}, {Field: resources.ARN, Equals: [<bus arns>]}], every events:PutEvents call addressing a bus whose ARN is in that Equals list is written into a gzipped .json.gz object under AWSLogs/<account>/CloudTrail/<region>/<yyyy>/<mm>/<dd>/ with eventName "PutEvents", eventSource "events.amazonaws.com", eventCategory "Data", managementEvent false, a resources entry {type: "AWS::Events::EventBus", ARN: <bus arn>} and recipientAccountId = the caller's account; a call to a bus NOT in the list is written nowhere. Bus names/ARNs, account, region and timestamps are values from the request and the caller's account, not fixed text.

Emulator: every configuration call is answered 200 — CreateBucket/PutBucketPolicy, CreateEventBus (twice), CreateTrail, the first PutEventSelectors naming bus A, StartLogging, GetTrailStatus (IsLogging=true) — and the first phase behaves correctly: PutEvents to bus A and bus B are both accepted (FailedEntryCount 0) and the trail bucket receives a log file holding exactly one PutEvents record, the one naming bus A, with the correct eventSource/eventCategory/managementEvent/resources.type/recipientAccountId (bus B is correctly absent). The second PutEventSelectors, which sets Equals to [arn A, arn B], is accepted and GetEventSelectors reads both ARNs back (the check's "widened selector does not name both buses" assertion passes). Subsequent PutEvents calls to bus B are then accepted but produce NO record: the replay ends at AssertionError: "no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen" — one record in total for the whole scenario, i.e. none for bus B after the widening.

Measurement caveat for the fixer: the harness computed its own poll budget as min(1500, time_left-120) and that came out negative (the "-60s" in the message), so the widened phase got exactly one send-and-read cycle. That cycle is the same promptness the FIRST phase satisfied in this very run, so the asymmetry — bus A delivered inside one read, bus B not delivered at all after the selector named it — is the grounded signal; delivery for a newly named resource must be as prompt as for the originally named one. After fixing the selector-reevaluation path, re-measure where the harness cap lands before judging promptness.

Why: a client that tunes data-event coverage does so by calling PutEventSelectors again and confirming with GetEventSelectors. Here GetEventSelectors reports the new coverage while no event for the newly covered bus is ever recorded, so the operator believes a bus is audited when it is not — the exact blind spot data-event selectors exist to close. Audit tooling reading the trail bucket reports zero EventBridge activity for every bus added after the trail's first selector.

Fix: the CloudTrail advanced-event-selector evaluator and its binding to the trail in the cloudtrail crate — the data-event matcher must read the trail's CURRENT stored selector set per event (the set GetEventSelectors returns) rather than a copy captured at the first PutEventSelectors or at StartLogging, and must re-evaluate resources.ARN Equals against the addressed bus ARN for every events:PutEvents call thereafter; the log-file writer must then flush a record for the newly matching resource as promptly as it already does for the originally matching one.

Traces: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### cloudtrail__events__s3` (0/1, 0%). The check is marked neither ALREADY FILED nor OWNED by an open issue.

[mismatch] cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
  File "check_cloudtrail__events__s3_put_events_is_logged_as_a_data_event_only_for_the_bus_a_selector_names.py", line 272, in run -> line 226, in poll
  AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen

Expected (AWS):
  - Phase 1, selector Equals [arn(bus A)]: PutEvents to bus A and bus B both accepted; the trail bucket holds a PutEvents record naming bus A (eventSource "events.amazonaws.com", eventCategory "Data", managementEvent false, resources [{type: "AWS::Events::EventBus", ARN: arn(bus A)}], recipientAccountId = caller account) and NO record naming bus B.
  - Phase 2, after PutEventSelectors sets Equals [arn(bus A), arn(bus B)] and GetEventSelectors reads both back: PutEvents to bus B is now recorded too, with a resources entry naming arn(bus B) and an eventTime after the widening; no record naming bus B may carry an eventTime from before the widening, and no PutEvents record may name a bus that is in no selector.

Actual (emulator): phase 1 passes in full — the log file is delivered and the bus-A record carries every expected field, and bus B is correctly absent. Phase 2's PutEventSelectors is accepted and GetEventSelectors echoes both ARNs, but the trail bucket still holds exactly 1 PutEvents record (the phase-1 bus-A record) and never gains one naming bus B, so the widened selector has no observable effect. No request in the scenario is refused: there is no diverging HTTP status, error code or error message; the divergence is isolated to re-evaluating a replaced AdvancedEventSelectors set against later data events. Bucket/bus/trail names, account id, region, the marker token, timestamps and the "-60s" harness budget are per-run values.

## Steps to Reproduce
Against the booted emulator (region/account from sts GetCallerIdentity):
1. s3: CreateBucket <log-bucket> (with CreateBucketConfiguration.LocationConstraint outside us-east-1); PutBucketTagging; PutBucketPolicy allowing cloudtrail.amazonaws.com s3:GetBucketAcl on arn:aws:s3:::<log-bucket> and s3:PutObject on arn:aws:s3:::<log-bucket>/AWSLogs/<account>/* with Condition StringEquals {aws:SourceArn: arn:aws:cloudtrail:<region>:<account>:trail/<trail>, s3:x-amz-acl: bucket-owner-full-control}.
2. events: CreateEventBus(Name=<bus-A>) and CreateEventBus(Name=<bus-B>); keep both returned EventBusArn values.
3. cloudtrail: CreateTrail(Name=<trail>, S3BucketName=<log-bucket>, IsMultiRegionTrail=false, IncludeGlobalServiceEvents=false); PutEventSelectors(TrailName=<trail>, AdvancedEventSelectors=[{Name="named buses only", FieldSelectors=[{Field: eventCategory, Equals: [Data]}, {Field: resources.type, Equals: [AWS::Events::EventBus]}, {Field: resources.ARN, Equals: [arn(bus-A)]}]}]); StartLogging(Name=<trail>); GetTrailStatus -> IsLogging=true.
4. events: PutEvents one entry to <bus-A> and one to <bus-B> (FailedEntryCount must be 0).
5. Poll s3 ListObjectsV2 Prefix="AWSLogs/", gunzip each .json.gz and collect "Records" with eventName == "PutEvents". OBSERVE: a record naming arn(bus-A) appears (correct), none naming arn(bus-B) (correct). Note how soon after step 4 it appears.
6. cloudtrail: PutEventSelectors(TrailName=<trail>, AdvancedEventSelectors=[... same, but {Field: resources.ARN, Equals: [arn(bus-A), arn(bus-B)]}]); GetEventSelectors -> both ARNs are returned.
7. events: PutEvents one entry to <bus-B>.
8. Repeat the poll of step 5. OBSERVE THE BUG: no PutEvents record naming arn(bus-B) ever appears — the bucket still holds only the single phase-1 record — even though delivery for arn(bus-A) in step 5 was observable on the first read after the call. Measure how long bus-B delivery takes, if it happens at all.
9. Re-replay cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names; it must pass before closing.
