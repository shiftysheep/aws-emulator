Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__serverlessrepo.duplicate-create-application-rejected-and-both-calls-reach-event-history
Issue-Key: cloudtrail__serverlessrepo.duplicate-create-application-rejected-and-both-calls-reach-event-history|_await_both#11|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.serverlessapplicationrepository#ServerlessApplicationRepository
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__serverlessrepo: Serverless Application Repository CreateApplication calls are never recorded in CloudTrail event history under serverlessrepo.amazonaws.com — neither the accepted call nor the ConflictException refusal

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Cause 1 of 1: a Serverless Application Repository CreateApplication leaves no CloudTrail record that LookupEvents can find under this service's event source.

AWS: serverlessrepo API calls are recorded by CloudTrail and returned by LookupEvents (EventName=CreateApplication) under eventSource `serverlessrepo.amazonaws.com` within the event-history delivery delay, whatever the outcome. Both calls of a duplicate-name pair are recorded as write events (`eventType: AwsApiCall`, `readOnly: false`, `awsRegion` the caller's Region, `recipientAccountId` the caller's account) naming the application in `requestParameters.name`: the accepted one carries `requestParameters.semanticVersion` as submitted and `responseElements.applicationId` equal to the created application id, the refused one carries `errorCode: ConflictException` and no `applicationId` in responseElements. Note the on-disk model records awsService.cloudTrailEventSource as `serverlessapplicationrepository.amazonaws.com`, while the eventSource AWS actually writes for this service — and the one the check filters on — is `serverlessrepo.amazonaws.com`.

Emulator: event history holds no CreateApplication record from this service at all. The serverlessrepo calls themselves were served correctly — the application was created with an id ending `:applications/<name>`, and the second create was refused with HTTP 409 `ConflictException` / `Application with id <application id> already exists.` — but after polling, 0 accepted and 0 refused records naming the application were found, and the check's "other records" bucket (records whose eventSource IS serverlessrepo.amazonaws.com but whose requestParameters name something else) was also empty. Hypothesis: the call is not recorded at all, or it is recorded under the model's `serverlessapplicationrepository.amazonaws.com` spelling rather than the `serverlessrepo.amazonaws.com` eventSource AWS uses.

Why: an account cannot audit who published or tried to publish a serverless application, and a refused publish leaves no trace; every CloudTrail-driven control keyed on serverlessrepo.amazonaws.com (compliance rules, security detections, publish notifications) never fires.

Fix: the CloudTrail recording path for the Serverless Application Repository crate's operations — emitting an AwsApiCall record under eventSource `serverlessrepo.amazonaws.com` with readOnly false, requestParameters (name, semanticVersion), responseElements.applicationId on success and errorCode on the refusal — and its ingestion into event history.

Traces: cloudtrail__serverlessrepo.duplicate-create-application-rejected-and-both-calls-reach-event-history.

## Evidence
Verdict mismatch, detail: `AssertionError: within 30s event history held 0 accepted and 0 refused CreateApplication record(s) naming the application; expected one of each; other records carried requestParameters keys []` (check_cloudtrail__serverlessrepo_duplicate_create_application_rejected_and_both_calls_reach_event_history.py:88). The empty "other records" set shows no record with eventSource serverlessrepo.amazonaws.com was returned at all, not merely one naming a different application.

Expected: two LookupEvents records with eventName CreateApplication and eventSource serverlessrepo.amazonaws.com naming the application — the accepted one with responseElements.applicationId = the created id and no errorCode, the refused one with errorCode ConflictException and no applicationId.
Actual: none; the duplicate refusal itself was correct (409, ConflictException, "Application with id <application id> already exists.").

## Steps to Reproduce
1. Call serverlessrepo.create_application(Name=<run-unique name>, Author=..., Description=..., SemanticVersion="1.0.0", TemplateBody=<a SAM template>) and keep the returned ApplicationId.
2. Call create_application again with the same Name — refused with 409 ConflictException / "Application with id <application id> already exists.".
3. Poll cloudtrail.lookup_events(LookupAttributes=[{AttributeKey: EventName, AttributeValue: CreateApplication}], StartTime=<2 minutes before step 1>) and keep the records whose eventSource is serverlessrepo.amazonaws.com.
4. AWS returns one accepted and one refused record naming the application; the emulator returns no records from that event source.
