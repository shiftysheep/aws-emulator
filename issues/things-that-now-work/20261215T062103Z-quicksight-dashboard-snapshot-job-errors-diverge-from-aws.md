Issue-Source: trace-sweep-divergence
Issue-Trace: quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected
Issue-Shape-Id: com.amazonaws.quicksight#QuickSight_20180401
Issue-Key: quicksight|StartDashboardSnapshotJob|4xx->4xx|$.Message
Issue-Key: quicksight|DescribeDashboardSnapshotJob|4xx->4xx|$.Message
Issue-Key: quicksight|StartDashboardSnapshotJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: quicksight|StartDashboardSnapshotJob|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.quicksight#QuickSight_20180401
Issue-Trace-Services: com.amazonaws.quicksight#QuickSight_20180401
Issue-Commit: dc94b8595decb8a231ac2217b2bd4f0cb2d1d914

# quicksight: dashboard snapshot job errors diverge from AWS in message text and validation precedence

> _Note: this issue was identified against the code base at commit `dc94b8595decb8a231ac2217b2bd4f0cb2d1d914`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDashboardSnapshotJob

## Description
The emulator's QuickSight dashboard-snapshot-job surface answers the right error *shape* but the wrong error *text*, and it checks resource existence before it validates the request body, so a request that AWS rejects as invalid input comes back as a not-found instead. Three distinct causes, all in the snapshot-job handlers of the quicksight service.

Cause 1 of 3: StartDashboardSnapshotJob on a dashboard that does not exist returns the wrong ResourceNotFoundException message.
AWS: Smithy: StartDashboardSnapshotJob errors include ResourceNotFoundException (errorKind client, httpError 404, members Message/ResourceType/RequestId, doc "One or more resources can't be found."). The message wording itself is recorded behavior only: the recorded response is HTTP 404, x-amzn-errortype ResourceNotFoundException, with Message exactly "Dashboard does not exist." — that whole string is fixed text for this error class, with no variable part: AWS does NOT interpolate the dashboard id or ARN into it.
Emulator: same 404 and same errortype, but Message is "Dashboard <dashboard-arn> is not found" (the recorded run shows the generated ARN of the probe dashboard interpolated into it; the ARN itself is a per-environment value, the defect is the template).
Why: clients and test suites that branch on, assert on, or surface the QuickSight error message see a message that never appears in AWS. Anything matching the documented "Dashboard does not exist." text fails against the emulator even though the status and error code line up, and the leaked ARN also changes per environment, so the response is not reproducible.
Fix: the StartDashboardSnapshotJob handler's not-found path — the message template it builds for ResourceNotFoundException when the dashboard lookup misses. It should emit the fixed text, not an ARN-interpolated one.
Traces: quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected#task#1.

Cause 2 of 3: DescribeDashboardSnapshotJob under a missing dashboard reports the snapshot job as missing instead of the dashboard.
AWS: Smithy: DescribeDashboardSnapshotJob (GET /accounts/{AwsAccountId}/dashboards/{DashboardId}/snapshot-jobs/{SnapshotJobId}) errors include ResourceNotFoundException (client, httpError 404). Recorded behavior: HTTP 404 with Message exactly "Dashboard does not exist." — AWS resolves the parent dashboard path label first and names the DASHBOARD as the missing resource, with the whole string as fixed text and no interpolated id.
Emulator: 404 with Message "DashboardSnapshotJob <snapshot-job-arn> is not found" — it attributes the miss to the child snapshot job and interpolates that job's ARN.
Why: a client cannot tell from the emulator which resource is actually absent. It reports the snapshot job as the missing resource when the dashboard that scopes it does not exist at all, so a caller that would re-create or re-target the dashboard instead retries or re-polls the job id, and message-based assertions on the documented text fail.
Fix: the DescribeDashboardSnapshotJob handler's lookup order and not-found message — validate/resolve the DashboardId path label before the SnapshotJobId one, and report the dashboard with the fixed message text.
Traces: quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected#task#2.

Cause 3 of 3: StartDashboardSnapshotJob does not validate UserConfiguration.AnonymousUsers, so an invalid request is answered 404 ResourceNotFoundException instead of 400.
AWS: Smithy: StartDashboardSnapshotJob.UserConfiguration targets SnapshotUserConfiguration, whose AnonymousUsers member is a SnapshotAnonymousUserList with @length min 1 max 1 ("An array of records that describe the anonymous users that the dashboard snapshot is generated for"); the operation models InvalidParameterValueException (client, httpError 400, doc "One or more parameters has a value that isn't valid."). Recorded behavior: when UserConfiguration carries no anonymous user objects, AWS answers HTTP 400 with Message exactly "No anonymous user objects were defined. At least one should even if it is empty" — the entire string is fixed text for this error class, with no request-derived values. Crucially this input validation runs BEFORE the dashboard-existence check: the same request names a dashboard that does not exist and AWS still answers the 400, not a 404.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message "Dashboard <dashboard-arn> is not found" — the existence check short-circuits and the AnonymousUsers constraint is never evaluated.
Why: the status class is wrong (404 vs 400), so a client sees a retryable/absent-resource condition where AWS reports a permanently malformed request. SDK retry and error-handling logic keyed on ResourceNotFoundException vs InvalidParameterValueException takes the wrong branch, and the caller is never told that its UserConfiguration is the actual problem.
Fix: StartDashboardSnapshotJob input validation — evaluate the SnapshotUserConfiguration/AnonymousUsers constraint and raise InvalidParameterValueException (400) before the handler performs the dashboard state lookup.
Traces: quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected#task#3.

Note: the separate ListTagsForResource divergence in this corpus is already owned by open issue 20261212T013549Z-quicksight-tag-round-trip-is-not-persisted-listtagsforresource.md and is not re-filed here. The open issue 20261209T120309Z-quicksight-startassetbundleimportjob-answers-one-generic-message-for-both concerns a different operation (StartAssetBundleImportJob) and does not cover any of the three causes above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (fixture quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected):

task#1 StartDashboardSnapshotJob — status expected 404, got 404 (OK). Body: $.Message value_mismatch — expected 'Dashboard does not exist.', got 'Dashboard arn:aws:quicksight:us-west-2:000000000000:dashboard/sim2real-probe-qs-dash-48e3aa26 is not found'. Fixed text expected: the complete sentence 'Dashboard does not exist.'; no part of it is request- or state-derived. The emulator's interpolated ARN segment is a per-environment value.

task#2 DescribeDashboardSnapshotJob — status expected 404, got 404 (OK). Body: $.Message value_mismatch — expected 'Dashboard does not exist.', got 'DashboardSnapshotJob arn:aws:quicksight:us-west-2:000000000000:dashboard/sim2real-probe-qs-dash-48e3aa26/snapshot-job/sim2real-probe-qs-snap-b7cead45 is not found'. The emulator names the child resource; AWS names the parent dashboard.

task#3 StartDashboardSnapshotJob — status expected 400, got 404. $.Message value_mismatch — expected 'No anonymous user objects were defined. At least one should even if it is empty' (entirely fixed text), got 'Dashboard arn:aws:quicksight:us-west-2:000000000000:dashboard/sim2real-probe-qs-dash-48e3aa26 is not found'. $headers.x-amzn-errortype shape_mismatch — the emulator sent 'ResourceNotFoundException' where AWS sends the modeled 400 InvalidParameterValueException.

Model evidence: Smithy StartDashboardSnapshotJob errors = {AccessDenied 401, InternalFailure 500, InvalidParameterValue 400, LimitExceeded 409, ResourceExists 409, ResourceNotFound 404, Throttling 429, UnsupportedPricingPlan 403, UnsupportedUserEdition 403}; SnapshotUserConfiguration.AnonymousUsers @length min 1 max 1. DescribeDashboardSnapshotJob errors = {AccessDenied 401, InternalFailure 500, ResourceNotFound 404, Throttling 429, UnsupportedUserEdition 403}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1, fixture quicksight-dashboard-snapshot-job-on-missing-dashboard-rejected.
2. Cause 1 (step task#1): POST /accounts/{AwsAccountId}/dashboards/{DashboardId}/snapshot-jobs for a DashboardId that was never created, with a valid SnapshotJobId, SnapshotConfiguration and a UserConfiguration containing one anonymous user. Observe HTTP 404 ResourceNotFoundException whose Message is 'Dashboard <arn> is not found' instead of 'Dashboard does not exist.'.
3. Cause 2 (step task#2): GET /accounts/{AwsAccountId}/dashboards/{DashboardId}/snapshot-jobs/{SnapshotJobId} for the same non-existent dashboard. Observe HTTP 404 whose Message names the DashboardSnapshotJob (with its ARN) instead of 'Dashboard does not exist.'.
4. Cause 3 (step task#3): repeat the POST of step 2 but with UserConfiguration carrying no anonymous user objects. Observe HTTP 404 / x-amzn-errortype ResourceNotFoundException instead of HTTP 400 InvalidParameterValueException with Message 'No anonymous user objects were defined. At least one should even if it is empty'.
