Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected
Issue-Key: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn|_wait_complete#27|AssertionError|raise AssertionError(
Issue-Key: codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected|_wait_complete#26|AssertionError|raise AssertionError(f"build still {build.get('currentPhase')!r} after {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e46b4ef30872c36275463e228bee3965f9ec6535

# codebuild__iam: a build started under an IAM-scoped service role never leaves currentPhase QUEUED, so no project-ARN policy-variable grant or per-project StartBuild grant can be observed (1 cause)

> _Note: this issue was identified against the code base at commit `e46b4ef30872c36275463e228bee3965f9ec6535`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1 — a build accepted by StartBuild on a project whose service role carries an IAM policy under test stays IN_PROGRESS with currentPhase 'QUEUED' and never reaches a terminal status, so the IAM-grant behaviour the checks exist to observe is never reached. This is the same lifecycle stall the `codebuild` suite shows; it is filed separately because it is grounded in checks the suite reports under the `codebuild__iam` service heading. Neighbouring open issues do not cover these checks: 20261228T071948Z-codebuild-kms-a-build-on-a-project-whose-5b245f.md and 20261229T160451Z-codebuild-kms-codebuild-a-build-on-a-project-whose-encryptionkey.md carry the codebuild__kms replay keys, and 20261025T014438Z-codebuild-builds-never-execute-so-no-report-or-test-case-flow-is-observable.md is about the report/test-case flow.
AWS: Smithy (com.amazonaws.codebuild): StatusType = SUCCEEDED | FAILED | FAULT | TIMED_OUT | IN_PROGRESS | STOPPED; BuildPhaseType = SUBMITTED | QUEUED | PROVISIONING | DOWNLOAD_SOURCE | INSTALL | PRE_BUILD | BUILD | POST_BUILD | UPLOAD_ARTIFACTS | FINALIZING | COMPLETED. AWS moves an accepted build out of QUEUED within seconds, runs the buildspec under the project's service role (so the role's policy — including a condition or resource written with the ${aws:...}/project-ARN policy variables — decides whether the build's own calls succeed), and ends the build with buildComplete=true. A build that cannot be scheduled is still ended by the service: queuedTimeoutInMinutes (default 480) makes it TIMED_OUT. A build is never left permanently QUEUED.
Emulator: BatchGetBuilds keeps reporting currentPhase 'QUEUED' with buildStatus IN_PROGRESS until each check's polling budget is exhausted — replay messages "build still 'QUEUED' after -30 s" and "build still 'QUEUED' after -60 s" (the budget figure is a per-run value; the invariant is that the build never leaves QUEUED). Because the build never runs, it performs no S3 upload under its own project ARN and no verdict on the scoped StartBuild grant is reachable.
Why: a client cannot verify any IAM behaviour that depends on a build actually running under its service role: a policy whose Resource is scoped with the project ARN is never exercised, the allowed upload never lands, and a caller waiting on the build (BatchGetBuilds polling or a waiter) waits forever instead of seeing SUCCEEDED or an access-denied build failure.
Fix: the codebuild service's build lifecycle — the phase-advance path that StartBuild hands a build to (moving it out of QUEUED into PROVISIONING and on to COMPLETED, setting buildStatus/buildComplete), and the queuedTimeoutInMinutes reaper that must end a build left QUEUED. The role-assumption/authorization path the build runs under is only observable once that advance happens.
Traces: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn, codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected.

## Evidence
From the replay report, service heading `codebuild__iam`:
- codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn: AssertionError: build still 'QUEUED' after -30 s.
- codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected: AssertionError: build still 'QUEUED' after -60 s.
Expected: BatchGetBuilds reports the build advancing out of currentPhase 'QUEUED' (QUEUED -> PROVISIONING -> ... -> COMPLETED) and ending with buildStatus SUCCEEDED and buildComplete=true, so the grant under test can be judged by what the build's own calls did; or, if it truly cannot be scheduled, ending TIMED_OUT once queuedTimeoutInMinutes elapses.
Actual: currentPhase stays 'QUEUED' with buildStatus IN_PROGRESS for the whole budget; no terminal status, no upload, no access-denied outcome. The elapsed-budget numbers (-30 s, -60 s) are per-run values.

## Steps to Reproduce
1. iam:CreateRole with a codebuild.amazonaws.com trust policy and iam:PutRolePolicy granting s3:PutObject scoped to the project (e.g. a Resource written with the project ARN).
2. codebuild:CreateProject with source {type: NO_SOURCE, buildspec: a version 0.2 spec that writes an object to the bucket}, artifacts {type: NO_ARTIFACTS}, environment {type: LINUX_CONTAINER, image: aws/codebuild/amazonlinux-x86_64-standard:5.0, computeType: BUILD_GENERAL1_SMALL}, serviceRole = that role, logsConfig cloudWatchLogs DISABLED, timeoutInMinutes 5.
3. codebuild:StartBuild on the project.
4. Poll codebuild:BatchGetBuilds on the returned id and read currentPhase: it stays 'QUEUED' with buildStatus 'IN_PROGRESS' indefinitely, so neither the allowed upload nor a refusal is ever observable.
