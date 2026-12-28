Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected|_poll_log_objects#31|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 4e8cdcf679b6c67eac73f30b66fdb60da2e6d9b5

# codebuild: StartBuild with an s3Logs logsConfigOverride never settles the build nor writes the gzipped build log to the S3 location, so the check exhausts its whole budget

> _Note: this issue was identified against the code base at commit `4e8cdcf679b6c67eac73f30b66fdb60da2e6d9b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: a build started by StartBuild with a logsConfigOverride that ENABLES s3Logs never produces an observable outcome — the check makes no progress past its post-start waits and is killed by its budget ("Check timed out after 60.0s") with no assertion ever reached.

RELATED, NOT COVERED: the open issues 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md and 20261217T090000Z-codebuild-some-builds-never-leave-in-progress-on-the-assembled-emulator.md describe the same family of symptom (builds resting at IN_PROGRESS/QUEUED), but neither carries this check's replay key: their Issue-Trace-Ids lists are build-inherits-defaulted-queued-timeout-unless-overridden, code-coverage-page-size-bounds, report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend, report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest, s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key, start-build-variable-override-reaches-build-while-project-keeps-none (first issue) and report-group-delete-with-reports-flag-removes-build-report, report-group-delete-without-reports-flag-rejected-while-report-held, start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected (second). Closing either does NOT re-replay this check, so it is filed here; if one change closes all three, close this issue against this trace_ids list.

AWS: Smithy: StartBuild.logsConfigOverride targets com.amazonaws.codebuild#LogsConfig, whose s3Logs member is an S3LogsConfig {status: LogsConfigStatusType (ENABLED|DISABLED), location, encryptionDisabled, bucketOwnerAccess: BucketOwnerAccess (NONE|READ_ONLY|FULL)}. Build.buildStatus targets StatusType (SUCCEEDED|FAILED|FAULT|TIMED_OUT|IN_PROGRESS|STOPPED): a build is a terminal-state resource — it leaves QUEUED, runs its phases and settles on a terminal StatusType with buildComplete=true. When s3Logs is ENABLED, the build's log is uploaded, gzipped, as a single object under the configured <bucket>/<prefix> location at the end of the run, written by the project's service role, and BatchGetBuilds reports logs.s3Logs.status=ENABLED with the overridden bucketOwnerAccess while BatchGetProjects still reports the project's own (DISABLED) s3Logs, because an override never mutates the project.

Emulator: the check never reaches any of its post-start assertions. Its only waits after StartBuild are (a) the BatchGetBuilds poll for a terminal buildStatus and (b) the ListObjectsV2 poll for an object under the s3Logs prefix; both depend on the build settling and the log being uploaded. Neither completes, and the check dies at its budget with the bare error "Check timed out after 60.0s" — no ClientError, no assertion text. Consistent with the related issues above, the build is left resting at IN_PROGRESS/QUEUED and no gzipped log object ever reaches the bucket.

Why: a client that enables S3 build logs — which is every pipeline that archives build output to a bucket rather than CloudWatch Logs — polls BatchGetBuilds for ever and never finds the log object it was told would be written. The build's logs.s3Logs block (status and bucketOwnerAccess) is never observable either, so a caller cannot confirm the override took effect, and the CLI/SDK wait loops hang instead of returning.

Fix: the CodeBuild build-run state machine — the code that claims a queued build, runs its phases, settles it on a terminal StatusType and, when s3Logs is ENABLED, uploads the gzipped log to the configured location under the project's service role. Not the StartBuild request parser: the request is accepted.

Traces: codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected (timeout, no traceback). The related issues above name the code pointers for the settle path.

## Evidence
Expected (AWS): after StartBuild with logsConfigOverride {cloudWatchLogs:{status:DISABLED}, s3Logs:{status:ENABLED, location:"<bucket>/<prefix>", bucketOwnerAccess:FULL}}, BatchGetBuilds eventually reports buildStatus SUCCEEDED with logs.s3Logs.status=ENABLED and logs.s3Logs.bucketOwnerAccess=FULL; exactly one gzipped object appears under <prefix>/ in the bucket and contains the build's echoed output; BatchGetProjects still reports the project's s3Logs.status=DISABLED.
Actual (emulator): the check makes no progress past StartBuild and is killed by its budget — "Error: Check timed out after 60.0s" — with no terminal buildStatus and no object under the prefix. (The bucket, role, project and build ids are per-run values, not requirements; the requirement is that the build settles and the log object is written.)

## Steps to Reproduce
1. Against the assembled emulator, CreateBucket and create an IAM role trusting codebuild.amazonaws.com with s3:PutObject/PutObjectAcl/GetBucketAcl/GetBucketLocation/PutBucketAcl on that bucket.
2. CreateProject with source {type: NO_SOURCE, buildspec: a version 0.2 spec whose build phase echoes a marker}, artifacts {type: NO_ARTIFACTS}, environment LINUX_CONTAINER/BUILD_GENERAL1_SMALL, and logsConfig {cloudWatchLogs: DISABLED, s3Logs: DISABLED}.
3. StartBuild with logsConfigOverride {cloudWatchLogs:{status:DISABLED}, s3Logs:{status:ENABLED, location:"<bucket>/build-logs", bucketOwnerAccess:"FULL"}}.
4. Poll BatchGetBuilds for a terminal buildStatus, then ListObjectsV2 on the bucket under build-logs/. Observed: the build never reaches a terminal status and no log object appears, so the caller blocks until its own timeout; expected a SUCCEEDED build carrying logs.s3Logs {status: ENABLED, bucketOwnerAccess: FULL} and one gzipped log object containing the echoed marker.
