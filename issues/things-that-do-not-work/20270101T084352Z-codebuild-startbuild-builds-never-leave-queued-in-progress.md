Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden codebuild.code-coverage-page-size-bounds codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend codebuild.report-group-delete-with-reports-flag-removes-build-report codebuild.report-group-delete-without-reports-flag-rejected-while-report-held codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected codebuild.start-build-variable-override-reaches-build-while-project-keeps-none codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden|_builds_done#18|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.code-coverage-page-size-bounds|_finished#16|AssertionError|raise AssertionError(f"build still {build['buildStatus']!r} at the deadline")
Issue-Key: codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.report-group-delete-with-reports-flag-removes-build-report|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key|_finish#13|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected|_wait_terminal#31|AssertionError|raise AssertionError(f"build stayed {build['buildStatus']!r} past its wait")
Issue-Key: codebuild.start-build-variable-override-reaches-build-while-project-keeps-none|_builds_done#19|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables|run#35|AssertionError|assert first == "INITIALIZED", f"downstream build's first phase is {first!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: e46b4ef30872c36275463e228bee3965f9ec6535

# codebuild: StartBuild builds never leave QUEUED/IN_PROGRESS (no terminal status, buildComplete never true), and a batch build-graph dependent build is never held in INITIALIZED (2 causes)

> _Note: this issue was identified against the code base at commit `e46b4ef30872c36275463e228bee3965f9ec6535`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Two net-new root causes in the CodeBuild emulator's build lifecycle, both grounded in failing behavioral checks of the `codebuild` suite. Related open issues describe an older/neighbouring symptom and do NOT cover these: 20261025T014438Z-codebuild-builds-never-execute-so-no-report-or-test-case-flow-is-observable.md (builds never execute), 20261228T071948Z-codebuild-kms-a-build-on-a-project-whose-5b245f.md and 20261229T160451Z-codebuild-kms-codebuild-a-build-on-a-project-whose-encryptionkey.md (the same QUEUED stall seen under the codebuild__kms suite), and the several 20261022/20261029 issues that report builds FAULTing at PROVISIONING — the failures below show the build never reaching PROVISIONING at all.

Cause 1 of 2 — a build accepted by StartBuild stays IN_PROGRESS in phase QUEUED forever; it reaches no terminal status.
AWS: Smithy (com.amazonaws.codebuild): StatusType = SUCCEEDED | FAILED | FAULT | TIMED_OUT | IN_PROGRESS | STOPPED; BuildPhaseType = SUBMITTED | QUEUED | PROVISIONING | DOWNLOAD_SOURCE | INSTALL | PRE_BUILD | BUILD | POST_BUILD | UPLOAD_ARTIFACTS | FINALIZING | COMPLETED; Build.buildComplete is a boolean that flips when the build ends. In AWS a build accepted by StartBuild leaves QUEUED within seconds onto PROVISIONING and then through the remaining phases to COMPLETED, and BatchGetBuilds reports buildStatus SUCCEEDED (or FAILED/FAULT/STOPPED) with buildComplete=true. A build that cannot be started is still ENDED by the service: Project.queuedTimeoutInMinutes (default 480) bounds how long a build may sit QUEUED, after which the build ends TIMED_OUT. AWS never leaves a build permanently IN_PROGRESS at QUEUED.
Emulator: BatchGetBuilds keeps returning buildStatus 'IN_PROGRESS' with currentPhase 'QUEUED' (and buildComplete false) for the whole of each check's polling budget — up to 240 s in code-coverage-page-size-bounds and the two report-group-delete checks, up to 600 s in start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected. Replay messages: "build still 'IN_PROGRESS' at the deadline", "build still IN_PROGRESS at phase 'QUEUED' when the budget ran out", "build stayed 'IN_PROGRESS' past its wait", "builds not terminal within -60s: {'<project>:<uuid>': 'IN_PROGRESS', '<project>:<uuid>': 'IN_PROGRESS'}" (the project names, build UUIDs and the exhausted-budget number are per-run values, not requirements). It happens for plain NO_SOURCE / NO_ARTIFACTS projects as well as for projects with S3 artifacts, with one build started and with two started concurrently.
Why: every data-plane behaviour that depends on a build ending is unobservable. A client polling BatchGetBuilds (or the codebuild waiters, CodePipeline, Step Functions .sync integrations, CDK/CFN custom resources) waits forever instead of seeing SUCCEEDED; reports, code-coverage rows, report-group trends, exported environment variables, reportArns and uploaded S3 artifacts are never produced; and because queuedTimeoutInMinutes is not enforced either, the build is not even reaped as TIMED_OUT.
Fix: the codebuild service's build lifecycle — the phase-advance path that StartBuild hands a build to (the worker/state transition that moves a build out of QUEUED into PROVISIONING and on to COMPLETED, sets phases[].phaseStatus/endTime/durationInSeconds, buildStatus and buildComplete), plus the queuedTimeoutInMinutes reaper that must end a build that stays QUEUED.
Traces: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden, codebuild.code-coverage-page-size-bounds, codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend, codebuild.report-group-delete-with-reports-flag-removes-build-report, codebuild.report-group-delete-without-reports-flag-rejected-while-report-held, codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest, codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key, codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected, codebuild.start-build-variable-override-reaches-build-while-project-keeps-none.

Cause 2 of 2 — in a batch build-graph, a build whose task depends on another is not held: its phase list starts at SUBMITTED, with no INITIALIZED phase before it.
AWS: recorded behavior only — the Smithy BuildPhaseType enum does not model this value, and AWS returns phase names outside the enum here. The recording shows that for a batch started with StartBuildBatch over a buildspec `batch/build-graph` with a `depend-on`, the dependent task's build is created immediately and its FIRST phase is INITIALIZED (the build is held, not yet submitted); SUBMITTED appears only afterwards, and that SUBMITTED phase's startTime is at or after the endTime of the build of the task it depends on. Each task's build then runs with its own graph entry's env.variables and exports them.
Emulator: the downstream build's phases[0].phaseType is 'SUBMITTED' — replay message "downstream build's first phase is 'SUBMITTED'". There is no INITIALIZED phase at all, so nothing records that the build was held for its dependency and a client cannot tell the hold from an immediate submission.
Why: a client reading a batch's member builds (console, CI dashboards, anything reconstructing the dependency ordering from phases) sees every graph build as submitted at once, loses the INITIALIZED hold that proves ordering, and cannot use phases[SUBMITTED].startTime as the point at which the dependency was satisfied.
Fix: the codebuild service's build-batch build-graph scheduler and the BuildPhase serialization for batch member builds — a build created for a task with `depend-on` must be recorded with a leading INITIALIZED phase and only get its SUBMITTED phase when its dependencies have ended.
Traces: codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables.

## Evidence
Cause 1 (build never leaves QUEUED), from the replay report:
- codebuild.code-coverage-page-size-bounds: AssertionError: build still 'IN_PROGRESS' at the deadline (240 s poll of BatchGetBuilds on a NO_SOURCE/NO_ARTIFACTS project; expected buildStatus SUCCEEDED with buildComplete=true and one reportArn).
- codebuild.report-group-delete-with-reports-flag-removes-build-report: AssertionError: build still 'IN_PROGRESS' at the deadline.
- codebuild.report-group-delete-without-reports-flag-rejected-while-report-held: AssertionError: build still 'IN_PROGRESS' at the deadline.
- codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend: AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out.
- codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest: AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out.
- codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key: AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out.
- codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected: AssertionError: build stayed 'IN_PROGRESS' past its wait (the check's earlier assertions passed: StartBuild correctly refused bucketOwnerAccess outside the enum with InvalidInputException / "Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or FULL"; only the accepted FULL build then stalled).
- codebuild.build-inherits-defaulted-queued-timeout-unless-overridden: AssertionError: builds not terminal within -60s: {'sim2real-cbqto-…:7205a1fd-…': 'IN_PROGRESS', 'sim2real-cbqto-…:7f97a3b9-…': 'IN_PROGRESS'} (two builds of one project, both stuck; the check had already consumed its budget polling).
- codebuild.start-build-variable-override-reaches-build-while-project-keeps-none: AssertionError: builds not terminal within -60s: {'sim2real-cbenv-…:a00023f9-…': 'IN_PROGRESS', 'sim2real-cbenv-…:dd65f879-…': 'IN_PROGRESS'}.
Expected in every case: the build leaves QUEUED, runs its phases and ends with buildStatus SUCCEEDED / buildComplete=true (or, if it could not be scheduled, ends TIMED_OUT once queuedTimeoutInMinutes elapses). Actual: buildStatus 'IN_PROGRESS', currentPhase 'QUEUED', indefinitely. Project/build names and UUIDs above are per-run values.

Cause 2 (batch graph hold), from the replay report:
- codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables: AssertionError: downstream build's first phase is 'SUBMITTED'.
Expected: down['phases'][0]['phaseType'] == 'INITIALIZED', a 'SUBMITTED' phase present, and phases['SUBMITTED']['startTime'] >= upstream build's endTime. Actual: the first phase is 'SUBMITTED'; no INITIALIZED phase exists.

## Steps to Reproduce
Cause 1:
1. iam:CreateRole with a codebuild.amazonaws.com trust policy.
2. codebuild:CreateProject with source {type: NO_SOURCE, buildspec: a version 0.2 spec with a build phase}, artifacts {type: NO_ARTIFACTS}, environment {type: LINUX_CONTAINER, image: aws/codebuild/amazonlinux-x86_64-standard:5.0, computeType: BUILD_GENERAL1_SMALL}, serviceRole = that role, logsConfig cloudWatchLogs DISABLED.
3. codebuild:StartBuild on the project (one build, or two to reproduce the concurrent case).
4. Poll codebuild:BatchGetBuilds on the returned build id. Observe buildStatus stays 'IN_PROGRESS' and currentPhase stays 'QUEUED' past 240 s and past 600 s; buildComplete never becomes true, and the build is never ended as TIMED_OUT by queuedTimeoutInMinutes (default 480) either.

Cause 2:
1. Create a role and a project as above whose buildspec declares `batch: build-graph:` with task `upstream` and task `downstream` carrying `depend-on: [upstream]`, each with its own `env.variables.GRAPH_STAGE`.
2. codebuild:StartBuildBatch on the project and wait for the batch to finish.
3. codebuild:BatchGetBuildBatches / BatchGetBuilds on the two member builds.
4. Read the downstream build's phases: its first element's phaseType is 'SUBMITTED'. Expected 'INITIALIZED' first, then 'SUBMITTED' with startTime at or after the upstream build's endTime.
