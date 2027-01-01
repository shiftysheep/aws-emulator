Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected
Issue-Key: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn|_wait_complete#27|AssertionError|raise AssertionError(
Issue-Key: codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected|_wait_complete#26|AssertionError|raise AssertionError(f"build still {build.get('currentPhase')!r} after {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4a67d377ed0000348ca2bd18a37838c6755edae9

# codebuild__iam: builds started by StartBuild never leave currentPhase QUEUED / buildComplete=false, so no IAM-scoped build ever reaches a terminal buildStatus

> _Note: this issue was identified against the code base at commit `4a67d377ed0000348ca2bd18a37838c6755edae9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: a build started with StartBuild stays in currentPhase 'QUEUED' with buildComplete=false forever; it never advances through the remaining build phases and never reaches a terminal buildStatus. Both failing checks in this service get through their IAM setup and their control-plane assertions (the second one even matches the AccessDeniedException refusal text for the ungranted sibling project exactly) and then time out waiting for the build to complete, so every cross-service CodeBuild+IAM behaviour that depends on a build actually running — ${codebuild:projectArn} policy-variable resolution for the artifact upload, and the post-grant SUCCEEDED build on the sibling project — cannot be observed at all.

AWS: Smithy (com.amazonaws.codebuild) models Build.currentPhase (String, drawn from BuildPhaseType = SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED), Build.buildStatus (StatusType = SUCCEEDED | FAILED | FAULT | TIMED_OUT | IN_PROGRESS | STOPPED) and Build.buildComplete (boolean, 'Whether the build is complete. True if complete; otherwise, false.'), plus Build.phases, Build.endTime and Build.artifacts. On real AWS a build accepted by StartBuild leaves QUEUED, walks the phase sequence, and within the project's timeoutInMinutes BatchGetBuilds reports buildComplete=true with a terminal buildStatus (SUCCEEDED for these echo/printf-only buildspecs), an endTime, a completed phases list, and — for the artifactsOverride S3 target — the artifact object written under the requested path/name. Build.timeoutInMinutes is documented as 'How long, in minutes ... for CodeBuild to wait before timing out this build if it does not get marked as completed', so even a build that never runs must become TIMED_OUT rather than sit in QUEUED indefinitely; Build.queuedTimeoutInMinutes likewise bounds the queued state.

Emulator: BatchGetBuilds keeps answering currentPhase='QUEUED' with buildComplete=false (and so no terminal buildStatus, no endTime, no further phases) for the whole polling budget, for every build these checks start (both the control build on the granted project and the build with the S3 artifactsOverride). Nothing is uploaded to the artifact bucket, and the queued/overall timeouts (timeoutInMinutes=5) never fire either.

Why: a client that starts a build and polls BatchGetBuilds until buildComplete — the documented and universal CodeBuild pattern, used by the CLI's `aws codebuild start-build` + wait loops, CodePipeline, and CI tooling — hangs forever against the emulator. It never sees SUCCEEDED/FAILED, never sees the artifact land, and never sees a TIMED_OUT fallback, so no build-dependent behaviour (artifact upload under a ${codebuild:projectArn}-scoped grant, service-role authorization of the upload, per-build phase reporting) can be exercised.

Fix: the CodeBuild build-execution state machine — the component that advances a started build out of QUEUED through its phases to a terminal buildStatus/buildComplete (and the queued/overall timeout that must terminate it if it cannot run), together with whatever drives the artifact upload at UPLOAD_ARTIFACTS.

Related open issues describe the same symptom for other service groupings — 20261226T080039Z-codebuild-builds-started-by-startbuild-never-leave-buildstatus.md (service 'codebuild'), 20261228T071948Z-codebuild-kms-a-build-on-a-project-whose-5b245f.md and 20261229T160451Z-codebuild-kms-codebuild-a-build-on-a-project-whose-encryptionkey.md (service 'codebuild__kms') — but none of them carries these codebuild__iam checks' replay keys, so they are filed here.

Traces: the two failing checks listed below.

## Evidence
Expected (AWS): BatchGetBuilds on a build started for a NO_SOURCE project whose buildspec only writes/echoes a file reports, within timeoutInMinutes, buildComplete=true and buildStatus='SUCCEEDED' with currentPhase='COMPLETED'; with artifactsOverride {type: S3, location: <bucket>, path: <projectArn>, name: 'bundle', packaging: NONE, namespaceType: NONE} the bucket then holds exactly <projectArn>/bundle/result.txt containing the bytes the build wrote.

Actual (emulator):
- codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn: AssertionError: build still 'QUEUED' after -30 s (polled BatchGetBuilds until the budget was exhausted; buildComplete stayed false, no artifact object was created in the bucket).
- codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected: AssertionError: build still 'QUEUED' after -60 s. This check's earlier assertions passed, including the sibling refusal ('AccessDeniedException', "User: arn:aws:sts::<account>:assumed-role/<caller-role>/<session> is not authorized to perform: codebuild:StartBuild on resource: <sibling project ARN> because no identity-based policy allows the codebuild:StartBuild action" — fixed text as quoted, with the assumed-role ARN, role name, session name and project ARN taken from the request/state), so only the terminal-build step diverges.

In both cases currentPhase is reported as 'QUEUED' indefinitely and buildStatus never becomes terminal; no TIMED_OUT is produced despite timeoutInMinutes=5 and the elapsed wall time.

## Steps to Reproduce
1. iam:CreateRole a service role trusted by codebuild.amazonaws.com (and, for the second check, a caller role assumable by the account root with an inline codebuild:StartBuild grant scoped to one project ARN).
2. codebuild:CreateProject with source {type: NO_SOURCE, buildspec: a version 0.2 spec whose build phase only writes/echoes a file}, artifacts {type: NO_ARTIFACTS}, environment {LINUX_CONTAINER, aws/codebuild/standard:7.0, BUILD_GENERAL1_SMALL}, serviceRole = that role, logsConfig disabled, timeoutInMinutes=5.
3. codebuild:StartBuild on the project (optionally with artifactsOverride {type: S3, location: <bucket>, path: <project ARN>, name: 'bundle', packaging: NONE, namespaceType: NONE}).
4. Poll codebuild:BatchGetBuilds(ids=[<build id>]) every 2 s.
5. Observe builds[0].currentPhase stays 'QUEUED' and builds[0].buildComplete stays false for the whole budget (≥ 600 s), instead of reaching buildComplete=true with buildStatus='SUCCEEDED' (or, failing that, 'TIMED_OUT' once timeoutInMinutes elapses); with the S3 artifactsOverride, list_objects_v2 on the bucket returns no artifact object.
