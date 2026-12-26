Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected greengrassv2__iot.group-deployment-revision-supersedes-job-for-new-members greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected greengrassv2__iot.thing-group-deployment-job-reaches-thing-added-later greengrassv2__iot.thing-group-deployment-runs-iot-job-but-thing-deployment-does-not greengrassv2__iot.thing-joining-deployed-group-receives-job-execution greengrassv2__iot.delete-deployment-removes-its-iot-job greengrassv2__iot.deployment-revision-cancels-previous-iot-job greengrassv2__iot.new-deployment-revision-cancels-previous-iot-job greengrassv2__iot.create-thing-arn-targets-deployment-without-iot-job greengrassv2__iot.deployment-job-configuration-reaches-its-iot-job greengrassv2__iot.deployment-rollout-rate-above-1000-rejected-creates-no-iot-job greengrassv2__iot.deployment-abort-threshold-above-100-rejected-creates-no-iot-job greengrassv2__iot.deployment-job-timeout-above-seven-days-rejected greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected greengrassv2__iot.deployment-tag-overwrite-replaces-value-keeps-other-keys greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected
Issue-Key: greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution|_settle#17|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution|_poll#6|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected|_await_execution#17|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.group-deployment-revision-supersedes-job-for-new-members|_wait_for#21|Timeout|time.sleep(pause_s)
Issue-Key: greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected|_wait_for#22|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.thing-group-deployment-job-reaches-thing-added-later|_wait_for#22|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.thing-group-deployment-runs-iot-job-but-thing-deployment-does-not|_wait_for#29|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.thing-joining-deployed-group-receives-job-execution|_wait_for#23|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.delete-deployment-removes-its-iot-job|_until#17|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.deployment-revision-cancels-previous-iot-job|_settle#15|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.new-deployment-revision-cancels-previous-iot-job|_wait_for#18|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.create-thing-arn-targets-deployment-without-iot-job|run#29|AssertionError|assert "iotJobId" not in direct, f"a deployment to one thing should name no IoT job, got {sorted(direct)!r}"
Issue-Key: greengrassv2__iot.deployment-job-configuration-reaches-its-iot-job|run#19|AssertionError|assert job["jobExecutionsRolloutConfig"] == ROLLOUT, (
Issue-Key: greengrassv2__iot.deployment-rollout-rate-above-1000-rejected-creates-no-iot-job|run#14|KeyError|rate = job["jobExecutionsRolloutConfig"]["maximumPerMinute"]
Issue-Key: greengrassv2__iot.deployment-abort-threshold-above-100-rejected-creates-no-iot-job|run#9|AssertionError|assert (code, text) == ("ValidationException", (
Issue-Key: greengrassv2__iot.deployment-job-timeout-above-seven-days-rejected|_refusal#12|AssertionError|raise AssertionError(f"the deployment was expected to be refused but was created: {result!r}")
Issue-Key: greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: greengrassv2__iot|TagResource|InvalidRequestException
Issue-Finder-Service: com.amazonaws.greengrassv2#GreengrassV2
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2 com.amazonaws.iot#AWSIotService
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# greengrassv2__iot: 8 net-new causes — the IoT job backing a deployment is inert (no member job executions, never IN_PROGRESS, not canceled on revision, not deleted with the deployment), iotJobConfiguration never reaches the job, two job-config limits are unenforced, DeleteJob on a managed job is allowed, and iot TagResource rejects a job ARN

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Eight net-new root causes in the bridge between greengrassv2 deployments and the IoT Jobs service, all under the report heading `### greengrassv2__iot`. None of these checks is marked ALREADY FILED or OWNED.

Cause 1 of 8: the IoT job a thing-group deployment creates has no job EXECUTIONS — no member thing of the targeted group ever gains one.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment returns iotJobId/iotJobArn for a thinggroup targetArn; that job is a real IoT job whose targets are the group, so IoT creates a job execution for every thing in the group. iot DescribeJobExecution(jobId=<iotJobId>, thingName=<member>) answers an execution whose status is QUEUED for a device that has not run it, ListJobExecutionsForJob(jobId) lists it (and lists it under status=QUEUED but not under SUCCEEDED), ListJobExecutionsForThing(thingName) names the job, and because a deployment's job is CONTINUOUS, a thing ADDED to the group after the deployment also gains a QUEUED execution. A thing outside the group gains none (DescribeJobExecution answers ResourceNotFoundException).
Emulator: no execution is ever created. Every check that waits for the member's execution to read QUEUED is killed at the harness budget — observed, verbatim: `Check timed out after 60.0s` — with DescribeJobExecution still answering ResourceNotFoundException for the member. The group/thing/deployment names are per-run; the requirement is that a job execution EXISTS, QUEUED, for each member thing of the targeted group.
Why: the job execution is how a Greengrass deployment actually reaches a core device. With none created, no device is ever told to deploy, every fleet-deployment progress API (DescribeJobExecution, ListJobExecutionsForJob/ForThing and their status filters) reports an empty fleet, and a client that waits for its devices to pick the deployment up waits forever against a control plane that reports the deployment created.
Fix: the greengrassv2 CreateDeployment handler and the iot Jobs state it writes — when the created job's target is a thing group, materialise a QUEUED job execution for every current member and, because the job is CONTINUOUS, for things added to the group later; keep things outside the group without one.
Traces: greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution, greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution, greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected, greengrassv2__iot.group-deployment-revision-supersedes-job-for-new-members, greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected, greengrassv2__iot.thing-group-deployment-job-reaches-thing-added-later, greengrassv2__iot.thing-group-deployment-runs-iot-job-but-thing-deployment-does-not, greengrassv2__iot.thing-joining-deployed-group-receives-job-execution.

Cause 2 of 8: the IoT job backing a deployment has no lifecycle — it never reaches IN_PROGRESS, is not CANCELED when a new revision supersedes the deployment, and is not removed when the deployment is deleted.
AWS: recorded behavior, consistent with the IoT Jobs model. A deployment's job is created with targetSelection CONTINUOUS and targets == [<the group ARN>], and DescribeJob reports status IN_PROGRESS while the deployment is ACTIVE. Creating a second deployment for the same target makes the previous revision INACTIVE (isLatestForTarget false) and its IoT job CANCELED, while the new revision's job becomes IN_PROGRESS and is the only one ListJobs(thingGroupName=<group>, status='IN_PROGRESS') names. CancelDeployment moves the job to CANCELED, and DeleteDeployment on a canceled deployment deletes the job: DescribeJob ends in ResourceNotFoundException with Message "Job {jobId} cannot be found." (fixed text with the job id from the request), and GetDeployment then answers ResourceNotFoundException "Deployment not found", as does a second DeleteDeployment.
Emulator: the job's status never moves off its initial value, so every poll for IN_PROGRESS (and the later CANCELED/not-found transitions) is killed at the harness budget — observed, verbatim: `Check timed out after 60.0s`.
Why: the IoT job status is the documented way to check a Greengrass deployment's progress. A client polling DescribeJob for IN_PROGRESS hangs; a client that supersedes a revision and waits for the old job to be CANCELED hangs; and a client that deletes a deployment and then checks the job is gone is left with a job the emulator still reports, so cleanup and revision bookkeeping can never be confirmed.
Fix: the greengrassv2 deployment lifecycle and the iot Jobs state it owns — set the created job IN_PROGRESS while its deployment is ACTIVE, CANCEL it on CancelDeployment and when a newer revision for the same target is created (marking the old deployment INACTIVE / isLatestForTarget false), and delete it on DeleteDeployment so DescribeJob answers ResourceNotFoundException "Job {jobId} cannot be found.".
Traces: greengrassv2__iot.delete-deployment-removes-its-iot-job, greengrassv2__iot.deployment-revision-cancels-previous-iot-job, greengrassv2__iot.new-deployment-revision-cancels-previous-iot-job.

Cause 3 of 8: CreateDeployment to a single THING target returns iotJobId/iotJobArn and creates an IoT job, which AWS does not do for a thing target.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment accepts a targetArn matching ^arn:[^:]*:iot:[^:]*:[0-9]+:(thing|thinggroup)/.+$ and its output members iotJobId and iotJobArn are OPTIONAL. The two kinds differ: a thinggroup deployment is carried by an IoT job, so the 201 carries iotJobId/iotJobArn; a deployment to a single thing carries NO IoT job, so both members are ABSENT from the response and no job exists for it.
Emulator: the thing target is served like a group. Observed, verbatim: `AssertionError: a deployment to one thing should name no IoT job, got ['ResponseMetadata', 'deploymentId', 'iotJobArn', 'iotJobId']`.
Why: a client branches on exactly these two members — job fields present means "a fleet deployment to track through IoT Jobs", absent means "a single-device deployment". With them always present, every single-device deployment is tracked down the wrong path, and the client waits on a job AWS would never have created.
Fix: the greengrassv2 CreateDeployment handler — dispatch on the targetArn's resource kind and, for `thing`, omit iotJobId/iotJobArn and create no IoT job.
Note: the open issue 20261216T214549Z-greengrassv2-iot-iot-data-a-deployment-to-a.md reports this same response-shape divergence as its Cause 1, but it is scoped to the heading `### greengrassv2__iot__iot-data` and owns only that heading's checks; the check filed here is listed under `### greengrassv2__iot` and is marked neither ALREADY FILED nor OWNED.
Traces: greengrassv2__iot.create-thing-arn-targets-deployment-without-iot-job.

Cause 4 of 8: the deployment's iotJobConfiguration is not carried to the IoT job — DescribeJob reports no jobExecutionsRolloutConfig.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment.iotJobConfiguration (DeploymentIoTJobConfiguration) carries jobExecutionsRolloutConfig, abortConfig and timeoutConfig, and Greengrass applies them verbatim to the IoT job it creates: iot DescribeJob(jobId=<iotJobId>) returns job.jobExecutionsRolloutConfig equal to what was submitted — including exponentialRate.baseRatePerMinute, exponentialRate.incrementFactor, exponentialRate.rateIncreaseCriteria.numberOfNotifiedThings and maximumPerMinute — and likewise job.timeoutConfig.inProgressTimeoutInMinutes and the abort criteria.
Emulator: the configuration is dropped. Observed, verbatim: `AssertionError: IoT job rollout {}, expected {'exponentialRate': {'baseRatePerMinute': 6, 'incrementFactor': 1.7, 'rateIncreaseCriteria': {'numberOfNotifiedThings': 4}}, 'maximumPerMinute': 35}` and, on a job created with jobExecutionsRolloutConfig.maximumPerMinute, `KeyError: 'maximumPerMinute'` when reading job["jobExecutionsRolloutConfig"]["maximumPerMinute"]. The specific numbers are the checks' inputs; the requirement is that the submitted jobExecutionsRolloutConfig (and timeoutConfig) is the job's.
Why: the rollout configuration is how a client throttles a fleet deployment. Dropped silently, the emulator reports a job with no rollout control at all, so a client cannot verify the throttle it asked for was applied, and an operator reading DescribeJob sees an unthrottled rollout where AWS would show the configured one.
Fix: the greengrassv2 CreateDeployment handler's job-creation path — map iotJobConfiguration's jobExecutionsRolloutConfig, abortConfig and timeoutConfig onto the IoT job record it writes so DescribeJob returns them.
Traces: greengrassv2__iot.deployment-job-configuration-reaches-its-iot-job, greengrassv2__iot.deployment-rollout-rate-above-1000-rejected-creates-no-iot-job.

Cause 5 of 8: the ValidationException for an abortConfig thresholdPercentage above 100 renders the rejected value as an integer, losing its double form.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment models ValidationException (client error, HTTP 400); abortConfig.criteriaList[].thresholdPercentage is a double whose value must be <= 100. The refusal message is "1 validation error detected: Value '<value>' at 'iotJobConfiguration.abortConfig.criteriaList.<n>.member.thresholdPercentage' failed to satisfy constraint: Member must have value less than or equal to 100" — the fixed text is "1 validation error detected: Value '", the member path, "' failed to satisfy constraint: Member must have value less than or equal to 100"; the rendered value and the index <n> come from the request, and because the member is a DOUBLE, 101 submitted as a number renders as "101.0", not "101".
Emulator: the code, path and constraint clause match but the value is rendered as an integer. Observed, verbatim: `CreateDeployment with thresholdPercentage 101 answered ('ValidationException', "1 validation error detected: Value '101' at 'iotJobConfiguration.abortConfig.criteriaList.1.member.thresholdPercentage' failed to satisfy constraint: Member must have value less than or equal to 100")`, where AWS writes Value '101.0'.
Why: the rendered value is the part of the message a client echoes to its user and the part message-equality tests pin. Rendering a modeled double as an integer makes the emulator's message differ from AWS's for every non-integral-looking double, so a client that round-trips the reported value back into the request reconstructs a different type than the one it sent.
Fix: the greengrassv2 validation-message renderer for range constraints — render the offending value using the member's modeled type, so a double renders in double form.
Traces: greengrassv2__iot.deployment-abort-threshold-above-100-rejected-creates-no-iot-job.

Cause 6 of 8: an iotJobConfiguration.timeoutConfig.inProgressTimeoutInMinutes above the seven-day maximum is accepted instead of refused.
AWS: recorded behavior — Greengrass relays IoT Jobs' own refusal. CreateDeployment with inProgressTimeoutInMinutes greater than 10080 (seven days) answers HTTP 400 ValidationException whose Message is "Provide valid timeout value, inProgressTimeoutInMinutes cannot be <value>. (Service: AWSIot; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)" — the fixed text is the sentence "Provide valid timeout value, inProgressTimeoutInMinutes cannot be " and the relayed suffix "(Service: AWSIot; Status Code: 400; Error Code: InvalidRequestException; Request ID: "/"; Proxy: null)", with the rejected value from the request and the Request ID being the downstream call's own per-run id. The refusal creates nothing (ListDeployments for the target is empty), and exactly 10080 is accepted with the IoT job's timeoutConfig reading {inProgressTimeoutInMinutes: 10080}.
Emulator: the over-limit value is accepted. Observed, verbatim: `AssertionError: the deployment was expected to be refused but was created: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': '...', 'iotJobId': '...', 'iotJobArn': 'arn:aws:iot:...:job/...'}` — HTTP 201 where AWS gives 400 ValidationException. The ids and the Request ID are per-run values; the divergence is the 201 and the missing error code and message.
Why: a client that computes a timeout (days x 1440, a configurable window) gets no signal it exceeded the service maximum; the deployment is created with a timeout the real service would never have stored, so the same template deploys here and fails in AWS.
Fix: the greengrassv2 CreateDeployment handler's validation of iotJobConfiguration.timeoutConfig — refuse inProgressTimeoutInMinutes > 10080 with the modeled ValidationException (400) and the relayed message above, before any deployment or job is created.
Traces: greengrassv2__iot.deployment-job-timeout-above-seven-days-rejected.

Cause 7 of 8: iot DeleteJob succeeds on an IoT job that a Greengrass deployment manages, where AWS refuses it.
AWS: recorded behavior — IoT refuses mutation of a Greengrass-managed job. DeleteJob(jobId=<the deployment's iotJobId>, force=true) answers HTTP 400 InvalidRequestException with Message "The job <jobId> is fully managed by AWS IoT Greengrass Deployment. Please retry the operation using management feature provided by AWS IoT Greengrass Deployment." — the fixed text is "The job " and " is fully managed by AWS IoT Greengrass Deployment. Please retry the operation using management feature provided by AWS IoT Greengrass Deployment.", with the job id taken from the request. After the refusal the job is untouched (DescribeJob still IN_PROGRESS, the member's execution still QUEUED), while the same forced DeleteJob on the caller's OWN job on the same thing group succeeds and leaves DescribeJob answering ResourceNotFoundException "Job <jobId> cannot be found.".
Emulator: the delete is allowed. Observed, verbatim: `AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}` — HTTP 200 where AWS gives 400 InvalidRequestException.
Why: AWS protects the deployment/job invariant by refusing the direct delete. Allowing it lets a client silently destroy the job that carries a live Greengrass deployment, leaving the deployment pointing at a job that no longer exists — a state the real service makes unreachable — and it makes the guard-rail untestable.
Fix: the iot DeleteJob handler (and the same ownership check for the other job mutations) — refuse a job whose owner is a Greengrass deployment with InvalidRequestException (400) and the message above, leaving the job and its executions unchanged.
Traces: greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected.

Cause 8 of 8: iot TagResource refuses an IoT JOB ARN as an unsupported resource type.
AWS: Smithy com.amazonaws.iot#TagResource takes resourceArn and tags and models InvalidRequestException (client error, HTTP 400). An IoT job ARN (arn:<partition>:iot:<region>:<account>:job/<jobId>) IS a taggable IoT resource: TagResource on the job returned by CreateDeployment succeeds and ListTagsForResource(resourceArn=<jobArn>) reads the tag back. The resource type AWS refuses here is a GREENGRASS deployment ARN passed to iot TagResource, which answers InvalidRequestException with Message "Invalid arn in request" (fixed text, no variable part), leaving the deployment's Greengrass-side tags untouched.
Emulator: the job ARN itself is refused. Observed, verbatim: `botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the TagResource operation: Invalid resource type in ARN: job` — HTTP 400 on the job ARN, where AWS returns success; the checks therefore never reach the greengrass-ARN refusal they exist to grade.
Why: a client tags the job behind a deployment to attribute cost and ownership on the IoT side. Here that tagging is impossible, and because the error class is the same one AWS uses for a genuinely wrong ARN, the client cannot distinguish "this ARN is not taggable" from "this emulator does not support tagging jobs". The emulator's message also differs from AWS's for the ARN class it does refuse ("Invalid resource type in ARN: job" vs "Invalid arn in request").
Fix: the iot TagResource/UntagResource/ListTagsForResource ARN parser and its taggable-resource-type table — accept the `job` resource type and store the tags against the job, and keep the "Invalid arn in request" refusal for ARNs of other services such as a greengrass deployment ARN.
Traces: greengrassv2__iot.deployment-tag-overwrite-replaces-value-keeps-other-keys, greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected.

## Evidence
Suite: 79/132 passed (59.8%). Per-service: greengrassv2__iot 3/34 (9%), 31 failed.

Cause 1 (all eight killed at the harness budget while waiting for a member thing's job execution):
[mismatch] greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution — `Check timed out after 60.0s` (poll: DescribeJobExecution(jobId=<iotJobId>, thingName=<member>) == QUEUED)
[mismatch] greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.group-deployment-revision-supersedes-job-for-new-members — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.thing-group-deployment-job-reaches-thing-added-later — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.thing-group-deployment-runs-iot-job-but-thing-deployment-does-not — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.thing-joining-deployed-group-receives-job-execution — `Check timed out after 60.0s`
  Expected: DescribeJobExecution(jobId, thingName=<member>) -> status 'QUEUED'; ListJobExecutionsForJob(jobId) lists it, status='QUEUED' lists it and status='SUCCEEDED' does not; ListJobExecutionsForThing(<member>) names the job; a thing added to the group afterwards also gains a QUEUED execution; a thing outside the group gains none.
  Actual: no execution ever exists; DescribeJobExecution keeps answering ResourceNotFoundException until the check is killed.

Cause 2:
[mismatch] greengrassv2__iot.delete-deployment-removes-its-iot-job — `Check timed out after 60.0s` (poll: DescribeJob status == IN_PROGRESS)
[mismatch] greengrassv2__iot.deployment-revision-cancels-previous-iot-job — `Check timed out after 60.0s`
[mismatch] greengrassv2__iot.new-deployment-revision-cancels-previous-iot-job — `Check timed out after 60.0s` (first wait: DescribeJob(jobId=<first revision>) status == IN_PROGRESS, then targets == [<group ARN>] and targetSelection == 'CONTINUOUS')
  Expected: the deployment's job reads IN_PROGRESS while ACTIVE; a second revision leaves the first job CANCELED and the first deployment INACTIVE/isLatestForTarget false while the new job is the only IN_PROGRESS one ListJobs(thingGroupName, status='IN_PROGRESS') names; CancelDeployment -> job CANCELED; DeleteDeployment -> DescribeJob ResourceNotFoundException "Job {jobId} cannot be found." and GetDeployment/second DeleteDeployment -> ResourceNotFoundException "Deployment not found".
  Actual: the job's status never leaves its initial value, so the first poll never settles.

Cause 3:
[mismatch] greengrassv2__iot.create-thing-arn-targets-deployment-without-iot-job
  AssertionError: a deployment to one thing should name no IoT job, got ['ResponseMetadata', 'deploymentId', 'iotJobArn', 'iotJobId']

Cause 4:
[mismatch] greengrassv2__iot.deployment-job-configuration-reaches-its-iot-job
  AssertionError: IoT job rollout {}, expected {'exponentialRate': {'baseRatePerMinute': 6, 'incrementFactor': 1.7, 'rateIncreaseCriteria': {'numberOfNotifiedThings': 4}}, 'maximumPerMinute': 35}
[error] greengrassv2__iot.deployment-rollout-rate-above-1000-rejected-creates-no-iot-job
  KeyError: 'maximumPerMinute' at `rate = job["jobExecutionsRolloutConfig"]["maximumPerMinute"]`

Cause 5:
[mismatch] greengrassv2__iot.deployment-abort-threshold-above-100-rejected-creates-no-iot-job
  AssertionError: CreateDeployment with thresholdPercentage 101 answered ('ValidationException', "1 validation error detected: Value '101' at 'iotJobConfiguration.abortConfig.criteriaList.1.member.thresholdPercentage' failed to satisfy constraint: Member must have value less than or equal to 100")
  Expected: the same code/path/constraint clause but Value '101.0'.

Cause 6:
[mismatch] greengrassv2__iot.deployment-job-timeout-above-seven-days-rejected
  AssertionError: the deployment was expected to be refused but was created: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': '7bc8e07c-...', 'iotJobId': '2e0fc892-...', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/2e0fc892-...'}
  Expected: HTTP 400 ValidationException "Provide valid timeout value, inProgressTimeoutInMinutes cannot be 10081. (Service: AWSIot; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)", no deployment listed for the target, and 10080 accepted with the job's timeoutConfig == {inProgressTimeoutInMinutes: 10080}.

Cause 7:
[mismatch] greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected
  AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}
  Expected: HTTP 400 InvalidRequestException "The job <jobId> is fully managed by AWS IoT Greengrass Deployment. Please retry the operation using management feature provided by AWS IoT Greengrass Deployment.", the job still IN_PROGRESS and the member's execution still QUEUED; the caller's own job on the same group deletes fine.

Cause 8:
[error] greengrassv2__iot.deployment-tag-overwrite-replaces-value-keeps-other-keys
  botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the TagResource operation: Invalid resource type in ARN: job
[error] greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected
  botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the TagResource operation: Invalid resource type in ARN: job
  Expected: iot TagResource(resourceArn=<iotJobArn>, tags=[{Key:'owner',Value:'team-red'}]) succeeds and ListTagsForResource(<iotJobArn>) reads owner back; only iot TagResource on the GREENGRASS deployment ARN is refused, with InvalidRequestException "Invalid arn in request", leaving the deployment's Greengrass tags unchanged.
  Actual: the job ARN itself is refused with "Invalid resource type in ARN: job", so neither check reaches its subject.

## Steps to Reproduce
Common setup: iot CreateThingGroup(<group>); iot CreateThing(<member>); iot AddThingToThingGroup(<group>, <member>); greengrassv2 CreateDeployment(targetArn=<groupArn>, deploymentName=<name>) and note deploymentId/iotJobId/iotJobArn.

Cause 1:
1. iot DescribeJobExecution(jobId=<iotJobId>, thingName=<member>): observe ResourceNotFoundException instead of an execution with status 'QUEUED'.
2. iot ListJobExecutionsForJob(jobId=<iotJobId>) and ListJobExecutionsForThing(thingName=<member>): both empty.
3. Add another thing to the group after the deployment: it likewise gains no execution.
4. Re-replay the eight checks listed under Cause 1 in trace_ids.

Cause 2:
1. iot DescribeJob(jobId=<iotJobId>): observe a status that never becomes IN_PROGRESS, and check job.targets == [<groupArn>] and job.targetSelection == 'CONTINUOUS'.
2. CreateDeployment again for the same <groupArn>: DescribeJob on the first job never becomes CANCELED and GetDeployment on the first deployment never becomes INACTIVE/isLatestForTarget false.
3. CancelDeployment then DeleteDeployment: DescribeJob never ends in ResourceNotFoundException "Job {jobId} cannot be found.".
4. Re-replay greengrassv2__iot.delete-deployment-removes-its-iot-job, greengrassv2__iot.deployment-revision-cancels-previous-iot-job, greengrassv2__iot.new-deployment-revision-cancels-previous-iot-job.

Cause 3:
1. iot CreateThing(<thing>); greengrassv2 CreateDeployment(targetArn=<thingArn>).
2. Observe iotJobId and iotJobArn present in the 201 body; AWS omits both for a thing target.
3. Re-replay greengrassv2__iot.create-thing-arn-targets-deployment-without-iot-job.

Cause 4:
1. CreateDeployment(targetArn=<groupArn>, iotJobConfiguration={jobExecutionsRolloutConfig:{exponentialRate:{baseRatePerMinute:6, incrementFactor:1.7, rateIncreaseCriteria:{numberOfNotifiedThings:4}}, maximumPerMinute:35}, timeoutConfig:{inProgressTimeoutInMinutes:45}}).
2. iot DescribeJob(jobId=<iotJobId>): observe jobExecutionsRolloutConfig == {} instead of the submitted configuration.
3. Re-replay greengrassv2__iot.deployment-job-configuration-reaches-its-iot-job and greengrassv2__iot.deployment-rollout-rate-above-1000-rejected-creates-no-iot-job.

Cause 5:
1. CreateDeployment(targetArn=<groupArn>, iotJobConfiguration={abortConfig:{criteriaList:[{..., thresholdPercentage:101.0}]}}).
2. Read Error.Message: observe Value '101' where AWS writes Value '101.0'.
3. Re-replay greengrassv2__iot.deployment-abort-threshold-above-100-rejected-creates-no-iot-job.

Cause 6:
1. CreateDeployment(targetArn=<groupArn>, iotJobConfiguration={timeoutConfig:{inProgressTimeoutInMinutes:10081}}): observe HTTP 201 instead of HTTP 400 ValidationException.
2. Confirm ListDeployments(targetArn=<groupArn>, historyFilter='ALL') is empty after a correct refusal, and that 10080 is accepted with the job's timeoutConfig set.
3. Re-replay greengrassv2__iot.deployment-job-timeout-above-seven-days-rejected.

Cause 7:
1. iot DeleteJob(jobId=<iotJobId>, force=true): observe HTTP 200 instead of HTTP 400 InvalidRequestException "The job <jobId> is fully managed by AWS IoT Greengrass Deployment. ...".
2. Confirm a job created directly with iot CreateJob on the same group still deletes successfully.
3. Re-replay greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected.

Cause 8:
1. iot TagResource(resourceArn=<iotJobArn>, tags=[{Key:'owner', Value:'team-red'}]): observe InvalidRequestException "Invalid resource type in ARN: job" instead of success.
2. After the fix, confirm iot ListTagsForResource(<iotJobArn>) reads owner back, and that iot TagResource on arn:<partition>:greengrass:<region>:<account>:deployments:<deploymentId> is refused with "Invalid arn in request" while the deployment's Greengrass tags are unchanged.
3. Re-replay greengrassv2__iot.deployment-tag-overwrite-replaces-value-keeps-other-keys and greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected.
