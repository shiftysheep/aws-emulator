Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__mediaconvert.create-job-event-records-request-and-validated-job cloudtrail__mediaconvert.create-queue-event-records-submitted-settings-and-queue-arn cloudtrail__mediaconvert.create-queue-under-taken-name-returns-existing-queue-and-event-records-both cloudtrail__mediaconvert.get-job-for-unknown-id-rejected-and-event-records-read-only-refusal cloudtrail__mediaconvert.create-job-on-missing-queue-rejected-and-event-records-not-found
Issue-Key: cloudtrail__mediaconvert.create-job-event-records-request-and-validated-job|run#29|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: cloudtrail__mediaconvert.create-queue-event-records-submitted-settings-and-queue-arn|run#19|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: cloudtrail__mediaconvert.create-queue-under-taken-name-returns-existing-queue-and-event-records-both|run#19|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: cloudtrail__mediaconvert.get-job-for-unknown-id-rejected-and-event-records-read-only-refusal|run#35|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: cloudtrail__mediaconvert.create-job-on-missing-queue-rejected-and-event-records-not-found|_refused#25|AssertionError|raise AssertionError(f"the call was accepted, answering {answer!r}")
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: 5bd69ce9d1b7145b494a1fb84dd31baa9f15ba56

# cloudtrail__mediaconvert: MediaConvert API calls are never recorded in CloudTrail event history, and ListJobs on a nonexistent queue answers 200 with an empty list instead of NotFoundException (2 causes)

> _Note: this issue was identified against the code base at commit `5bd69ce9d1b7145b494a1fb84dd31baa9f15ba56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Two net-new root causes, both grounded in failing behavioral checks listed under the suite's `### cloudtrail__mediaconvert` heading.

Cause 1 of 2: no MediaConvert management event ever appears in CloudTrail event history, so CloudTrail LookupEvents answers an empty event set for CreateQueue, CreateJob and GetJob.
  AWS: MediaConvert is a CloudTrail-integrated service — every MediaConvert API call is captured as a management event and is readable from event history through cloudtrail:LookupEvents within roughly 5 to 15 minutes (https://docs.aws.amazon.com/mediaconvert/latest/ug/logging-using-cloudtrail.html). Smithy (cloudtrail): LookupEvents takes LookupAttributes with AttributeKey=EventName and returns Events[].CloudTrailEvent, a JSON document whose members include eventID, eventSource ("mediaconvert.amazonaws.com"), eventName, readOnly, errorCode, awsRegion, recipientAccountId, requestParameters and responseElements. For a write call such as CreateQueue/CreateJob the record carries readOnly=false, no errorCode on success, requestParameters holding the submitted members (camelCase) and responseElements holding the answered resource (queue/job); for a refused call the record still exists and carries errorCode plus responseElements.errorType/httpStatus/message/operation. Read calls such as GetJob are recorded with readOnly=true. CreateJob records mask the input file location as "***" in both requestParameters.settings and responseElements.job.settings.
  Emulator: the MediaConvert calls themselves succeed (CreateQueue/CreateJob/GetJob answer correctly), but LookupEvents paginated with AttributeKey=EventName / AttributeValue=CreateJob|CreateQueue|GetJob returns successfully with zero matching events, for the whole 1200 s budget the checks poll. No throttling error is raised — the event set is simply empty, so the records are never written at all.
  Why: a client auditing MediaConvert — compliance tooling that reconstructs who submitted which job, change-tracking on queue settings, or a poll that waits for a call's audit record before proceeding — never reaches a verdict: it either loops to its own timeout or concludes the call never happened. Error-path auditing is equally lost: a refused CreateJob leaves no record carrying errorCode/NotFoundException, so an operator cannot distinguish "refused" from "never attempted".
  Fix: the audit-recording path that feeds cloudtrail's LookupEvents state — MediaConvert's operation handlers emit no audit record (success or refusal), so nothing is ever appended for cloudtrail to look up. It belongs in the shared audit/event-recording hook invoked per operation plus cloudtrail's LookupEvents state, not in the MediaConvert responses, which are already correct.
  Traces: cloudtrail__mediaconvert.create-job-event-records-request-and-validated-job, cloudtrail__mediaconvert.create-queue-event-records-submitted-settings-and-queue-arn, cloudtrail__mediaconvert.create-queue-under-taken-name-returns-existing-queue-and-event-records-both, cloudtrail__mediaconvert.get-job-for-unknown-id-rejected-and-event-records-read-only-refusal.
  Note: the open issue 20261108T081736Z-autoscaling-cloudtrail-auto-scaling-control-plane-calls-are-never-auditable.md reports the same shape of gap for Auto Scaling and 20261029T173328Z-cloudtrail-records-and-delivers-no-audit-record-for.md for transport/service-principal attribution; neither covers MediaConvert's operations, and the suite did not mark these checks as owned.

Cause 2 of 2: MediaConvert ListJobs does not validate that the Queue it is filtered by exists.
  AWS: ListJobs (Smithy: GET /2017-08-29/jobs, Queue bound to the `queue` query string) models NotFoundException with httpError 404. AWS resolves the named queue first and refuses an absent one; the recorded behavior for this check is error code "NotFoundException" with message "The resource you specified in queue was not found." — fixed text with the member name (`queue`) as its only variable part, exactly as CreateJob already answers for the same absent queue in the same check (that CreateJob assertion passed in the emulator).
  Emulator: mc.list_jobs(Queue=<arn of a queue that was never created>) is accepted and answers HTTP 200 with {'Jobs': []}.
  Why: a client that lists a queue's jobs cannot tell "this queue is empty" from "this queue does not exist" — a typo'd or deleted queue reads as a healthy empty queue, so pollers that wait for a job to appear on a mis-named queue spin forever and reconciliation logic silently treats absent queues as drained.
  Fix: the ListJobs handler's input validation/queue resolution in the MediaConvert service crate — reuse the queue lookup CreateJob already performs and raise the same NotFoundException (404) before returning a page.
  Traces: cloudtrail__mediaconvert.create-job-on-missing-queue-rejected-and-event-records-not-found (fails at the ListJobs assertion, after the CreateJob refusal assertion passed).

## Evidence
Cause 1 — expected: LookupEvents(LookupAttributes=[{EventName: CreateQueue}]) eventually returns a record with eventSource "mediaconvert.amazonaws.com", eventName "CreateQueue", readOnly false, errorCode absent, requestParameters naming the submitted name/description/status/tags and responseElements.queue naming the new ARN. Actual: the paginator returns no matching events for the full 1200 s budget.
  AssertionError: event history held no CreateJob record for the job within 1200 s
  AssertionError: event history held no CreateQueue record naming the queue within 1200 s
  AssertionError: within 1200 s event history held CreateQueue records for 0 of the 2 calls
  AssertionError: within 1200 s event history held GetJob records for 0 of the 2 ids

Cause 2 — expected: ListJobs(Queue=<absent queue ARN>) raises NotFoundException (HTTP 404) with message "The resource you specified in queue was not found."; actual:
  AssertionError: the call was accepted, answering {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Jobs': []}
In the same check, CreateJob with the same absent queue correctly answered ('NotFoundException', 'The resource you specified in queue was not found.'), so the code/message pair is already available in the emulator and only ListJobs skips the lookup.

## Steps to Reproduce
Cause 1: create a MediaConvert queue (CreateQueue), submit a job on it (CreateJob) and read it back (GetJob); then poll cloudtrail LookupEvents with LookupAttributes=[{AttributeKey: 'EventName', AttributeValue: 'CreateQueue'|'CreateJob'|'GetJob'}] and StartTime a couple of minutes earlier. Observe that no event is ever returned. Replay cloudtrail__mediaconvert.create-job-event-records-request-and-validated-job, .create-queue-event-records-submitted-settings-and-queue-arn, .create-queue-under-taken-name-returns-existing-queue-and-event-records-both and .get-job-for-unknown-id-rejected-and-event-records-read-only-refusal.

Cause 2: create a queue, then call ListJobs with Queue set to an ARN that was never created (e.g. the real queue ARN with a suffix appended). Observe HTTP 200 and {'Jobs': []} instead of a 404 NotFoundException. Replay cloudtrail__mediaconvert.create-job-on-missing-queue-rejected-and-event-records-not-found.
