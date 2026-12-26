Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-collaboration-privacy-budget-template-member-view
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-collaboration-privacy-budget-template-member-view cleanrooms-privacy-budget-template-lifecycle cleanrooms-protected-job-cancel-settles-cancelled cleanrooms-start-protected-job-validation-surface
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetCollaborationPrivacyBudgetTemplate|2xx->2xx|$.collaborationPrivacyBudgetTemplate.arn
Issue-Key: cleanrooms|UpdateProtectedJob|2xx->2xx|$.protectedJob.jobParameters.parameters
Issue-Key: cleanrooms|UpdateProtectedJob|2xx->2xx|$.protectedJob.statistics
Issue-Key: cleanrooms|GetProtectedJob|2xx->2xx|$.protectedJob.statistics
Issue-Key: cleanrooms|ListProtectedJobs|2xx->2xx|$.protectedJobs[*]
Issue-Related: 20261216T161646Z-cleanrooms-protected-job-plane-skips-authorization-and-template.md
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# cleanrooms protected-job reads and collaboration privacy-budget ARN drop modeled members and list phantom jobs

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCollaborationPrivacyBudgetTemplate

## Description
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200; 659 of 761 steps passed, so these are fidelity divergences, not a bootstrap gap). This issue bundles FOUR causes; ALL FOUR must be closed before it is submitted.

Cause 1 of 4: GetCollaborationPrivacyBudgetTemplate returns a privacy-budget-template ARN that drops the membership scope. (fixture cleanrooms-collaboration-privacy-budget-template-member-view, step task#4; same key also on cleanrooms-privacy-budget-template-lifecycle#task#7)
  AWS: Smithy: GetCollaborationPrivacyBudgetTemplate is GET /collaborations/{collaborationIdentifier}/privacybudgettemplates/{privacyBudgetTemplateIdentifier} and returns the required output member collaborationPrivacyBudgetTemplate (target CollaborationPrivacyBudgetTemplate), whose `arn` member is required. Recorded behavior: AWS answers with the membership-scoped form arn:aws:cleanrooms:<region>:<accountId>:membership/<membershipId>/privacybudgettemplate/<privacyBudgetTemplateId>, where region, account id, membership id and template id all come from the request and the resource's own state. (The model's PrivacyBudgetTemplateArn @pattern is the looser ^arn:aws:[\w]+:...:privacybudgettemplate/[\d\w-]+$; the recording is the authority for the segment layout.)
  Emulator: HTTP 200, but $.collaborationPrivacyBudgetTemplate.arn omits the membership/<membershipId>/ segment, yielding arn:aws:cleanrooms:<region>:<accountId>:privacybudgettemplate/<templateId>. Region, account id and template id are per-environment values and are not the divergence; the missing membership path segment is.
  Why: the same logical resource is named by two different ARNs depending on which call produced it, so a client that caches the ARN from the creating member's view and compares it with the collaboration view sees a mismatch; anything that keys state, tags or IAM resource statements on the ARN, or that parses the membership id back out of it, breaks.
  Fix: the GetCollaborationPrivacyBudgetTemplate handler/serializer's ARN construction - it must emit the stored membership-scoped ARN (the same builder the create/read paths use) instead of composing a bare privacybudgettemplate ARN. The open issue 20261214T054322Z-cleanrooms-updateprivacybudgettemplate-returns-a-privacy-budget-template-arn.md reports the identical segment loss on UpdatePrivacyBudgetTemplate but carries no key for this operation or this step, so this divergence is still failing and is reported here.
  Traces: cleanrooms-collaboration-privacy-budget-template-member-view#task#4, cleanrooms-privacy-budget-template-lifecycle#task#7.

Cause 2 of 4: UpdateProtectedJob's protectedJob omits both jobParameters.parameters and statistics. (fixture cleanrooms-protected-job-cancel-settles-cancelled, step task#17; same key also on task#20)
  AWS: Smithy: UpdateProtectedJob is PATCH /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier} with required output member protectedJob (target ProtectedJob); ProtectedJob.jobParameters targets ProtectedJobParameters (whose `parameters` is a sensitive JobParameterMap) and ProtectedJob.statistics targets ProtectedJobStatistics (whose totalDurationInMillis is 'the duration of the protected job, from creation until job completion, in milliseconds'). Recorded behavior only: the update response for a job started with no runtime parameters carries jobParameters.parameters as an EMPTY MAP ({}) and carries statistics with a totalDurationInMillis value - both members are PRESENT, not absent (the duration's numeric value is per-run and is not the requirement).
  Emulator: HTTP 200 with $.protectedJob.jobParameters.parameters missing (expected {}, got None) and $.protectedJob.statistics missing (expected {'totalDurationInMillis': ...}, got None).
  Why: an SDK consumer that reads job.statistics.totalDurationInMillis to report how long a job took, or job.jobParameters.parameters to echo/re-submit the job's runtime configuration, dereferences absent members where AWS always supplies them, so a cancel/update round-trip is not shape-stable against AWS.
  Fix: the protected-job serializer/state construction behind UpdateProtectedJob - persist parameters as an empty map when the request supplied none, and compute/emit statistics.totalDurationInMillis from the job's createTime and its terminal time.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#task#17 and #task#20.

Cause 3 of 4: GetProtectedJob's protectedJob omits statistics (alongside the parameters omission). (fixture cleanrooms-protected-job-cancel-settles-cancelled, step task#18)
  AWS: Smithy: GetProtectedJob is GET /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier} with required output member protectedJob; ProtectedJob.statistics targets ProtectedJobStatistics (totalDurationInMillis: job duration from creation until completion, in milliseconds). Recorded behavior only: a read of a settled job reports statistics with a totalDurationInMillis value, and jobParameters.parameters as {}.
  Emulator: HTTP 200 with $.protectedJob.statistics missing (expected {'totalDurationInMillis': ...}, got None) and $.protectedJob.jobParameters.parameters missing (expected {}, got None).
  Why: a client cannot read a completed job's duration at all - the member AWS always populates on a settled job is simply absent, so dashboards and cost/duration checks on protected jobs read null.
  Fix: the protected-job state/serializer the GetProtectedJob read path uses - record the job's terminal time and emit statistics.totalDurationInMillis on every read of a settled job. Note: the open issue 20261216T161646Z-cleanrooms-protected-job-plane-skips-authorization-and-template.md covers the jobParameters.parameters omission on this step as its cause 4, but carries NO key for the missing statistics member, so the statistics half of this step is still failing and is reported here.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#task#18.

Cause 4 of 4: ListProtectedJobs enumerates a phantom job that AWS never created. (fixture cleanrooms-start-protected-job-validation-surface, step task#6)
  AWS: Smithy: ListProtectedJobs is GET /memberships/{membershipIdentifier}/protectedJobs with required output member protectedJobs (ProtectedJobSummaryList). Recorded behavior: after a StartProtectedJob that AWS refused (the request named an analysis template ARN that exists in no collaboration, so AWS answered 404 ResourceNotFoundException and wrote no state), the membership's job list is EMPTY - the refused start leaves no summary behind.
  Emulator: HTTP 200 with $.protectedJobs[0] extra - a summary for a job in status SUBMITTED, with the membership id/ARN of the request, is listed even though the start that produced it should have been refused.
  Why: a client that lists jobs to reconcile work it believes it started sees a job id for work AWS never accepted; that phantom then settles as if it ran, so a typo'd or cross-collaboration template ARN shows up as a real, billable-looking job instead of a synchronous refusal.
  Fix: the StartProtectedJob handler's pre-flight validation must reject before any job state is written, so the ListProtectedJobs read path over that membership's state returns an empty list. The open issue 20261216T161646Z-cleanrooms-protected-job-plane-skips-authorization-and-template.md reports the StartProtectedJob 404 itself (its cause 3) but carries no key for this ListProtectedJobs step, so the leaked listing is still failing and is reported here.
  Traces: cleanrooms-start-protected-job-validation-surface#task#6.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true, 659/761 steps passed, 102 mismatched, score 86.6%).

Cause 1 - cleanrooms-collaboration-privacy-budget-template-member-view#task#4, GetCollaborationPrivacyBudgetTemplate, expected 200, got 200:
  $.collaborationPrivacyBudgetTemplate.arn: value_mismatch
    expected 'arn:aws:cleanrooms:us-west-2:000000000000:membership/fa38727a-3d16-4f69-86bb-4130d845fb81/privacybudgettemplate/d21d02ed-2d93-474d-b7a1-1f67f1130a67'
    got      'arn:aws:cleanrooms:us-west-2:000000000000:privacybudgettemplate/d21d02ed-2d93-474d-b7a1-1f67f1130a67'
  (same cluster key on cleanrooms-privacy-budget-template-lifecycle#task#7; the ids above are this run's per-environment values filling the template - the requirement is the membership/<membershipId>/ segment)

Cause 2 - cleanrooms-protected-job-cancel-settles-cancelled#task#17 (and #task#20), UpdateProtectedJob, expected 200, got 200:
  $.protectedJob.jobParameters.parameters: missing (expected {}, got None)
  $.protectedJob.statistics: missing (expected {'totalDurationInMillis': <shaped-not-asserted>}, got None)

Cause 3 - cleanrooms-protected-job-cancel-settles-cancelled#task#18, GetProtectedJob, expected 200, got 200:
  $.protectedJob.jobParameters.parameters: missing (expected {}, got None)
  $.protectedJob.statistics: missing (expected {'totalDurationInMillis': <shaped-not-asserted>}, got None)

Cause 4 - cleanrooms-start-protected-job-validation-surface#task#6, ListProtectedJobs, expected 200, got 200:
  $.protectedJobs[0]: extra (expected None, got a summary with status 'SUBMITTED', the request's membershipId/membershipArn, receiverConfigurations [] and jobComputePayerAccountId '000000000000')

Model evidence: ProtectedJob.statistics -> ProtectedJobStatistics.totalDurationInMillis; ProtectedJob.jobParameters -> ProtectedJobParameters.parameters (sensitive JobParameterMap); CollaborationPrivacyBudgetTemplate.arn is a required member of the required GetCollaborationPrivacyBudgetTemplate output; ListProtectedJobs.protectedJobs is required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: create a collaboration + membership, POST /memberships/{membershipId}/privacybudgettemplates, then GET /collaborations/{collaborationId}/privacybudgettemplates/{privacyBudgetTemplateId} and compare the arn with the create response's - the collaboration view omits the membership/<membershipId>/ segment. Re-replay cleanrooms-collaboration-privacy-budget-template-member-view step task#4 (and cleanrooms-privacy-budget-template-lifecycle step task#7).
3. Cause 2: StartProtectedJob with jobParameters carrying no parameters, then PATCH /memberships/{membershipId}/protectedJobs/{jobId} with targetStatus=CANCELLED and inspect $.protectedJob - jobParameters.parameters and statistics are both absent where AWS returns {} and a totalDurationInMillis. Re-replay cleanrooms-protected-job-cancel-settles-cancelled steps task#17 and task#20.
4. Cause 3: GET /memberships/{membershipId}/protectedJobs/{jobId} for a settled job - $.protectedJob.statistics is absent. Re-replay cleanrooms-protected-job-cancel-settles-cancelled step task#18.
5. Cause 4: POST /memberships/{membershipId}/protectedJobs with jobParameters.analysisTemplateArn naming a template id that was never created (AWS refuses 404 and writes nothing), then GET /memberships/{membershipId}/protectedJobs - AWS returns an empty protectedJobs list, the emulator lists a SUBMITTED job. Re-replay cleanrooms-start-protected-job-validation-surface step task#6.
