Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key
Issue-Key: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key|run#34|AssertionError|assert time.monotonic() < deadline, f"build still {build.get('currentPhase')!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# codebuild: a build on a project whose encryptionKey is an alias never leaves currentPhase QUEUED, so the artifact is never written under the aliased key

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: StartBuild on a project configured with encryptionKey = alias/<name> returns a build that stays in currentPhase QUEUED and never sets buildComplete, so none of the build's downstream effects happen.
AWS: recorded behavior only — a build started on a NO_SOURCE project with an S3 artifact runs its phases to completion, BatchGetBuilds reports buildComplete=true with buildStatus SUCCEEDED, the build carries the project's key as the alias ARN arn:aws:kms:<region>:<account>:alias/<name>, and the uploaded artifact answers HeadObject with ServerSideEncryption "aws:kms" and SSEKMSKeyId equal to the key ARN the alias resolves to.
Emulator: BatchGetBuilds keeps answering currentPhase 'QUEUED' with buildComplete unset until the check's deadline (harness: "build still 'QUEUED'"), so no artifact is uploaded and the alias-to-key-ARN resolution on the artifact's SSE-KMS headers is never observable. The project's stored encryptionKey (alias ARN) and artifacts.encryptionDisabled=false were correct — only the build's progression diverges.
Why: any client that starts a build and waits for it — the normal CodeBuild contract — waits forever; artifacts, reports and the SSE-KMS sealing of outputs never materialize.
Fix: the build execution/state machine behind StartBuild and BatchGetBuilds (phase progression out of QUEUED).
Note: this is the same symptom as the open issues 20261226T080039Z-codebuild-builds-started-by-startbuild-never-leave-buildstatus.md and 20261228T071948Z-codebuild-kms-a-build-on-a-project-whose-5b245f.md; neither carries this check's replay key, so it is filed here for the alias-key artifact path.
Traces: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key

## Evidence
Expected: BatchGetBuilds -> buildComplete true, buildStatus 'SUCCEEDED', build.encryptionKey = 'arn:aws:kms:<region>:<account>:alias/<name>', and HeadObject on out/sealed.txt -> ('aws:kms', '<key arn the alias names>').
Actual: BatchGetBuilds -> currentPhase 'QUEUED', buildComplete never true; AssertionError: build still 'QUEUED'. No artifact object is ever written.

## Steps to Reproduce
1. kms:CreateKey, then kms:CreateAlias alias/<name> targeting it.
2. s3:CreateBucket for artifacts; iam:CreateRole trusted by codebuild.amazonaws.com.
3. codebuild:CreateProject with source NO_SOURCE + buildspec, artifacts type S3 into that bucket, and encryptionKey = 'alias/<name>'.
4. codebuild:StartBuild, then poll codebuild:BatchGetBuilds — currentPhase stays 'QUEUED' and buildComplete is never set.
5. s3:HeadObject out/sealed.txt — the object does not exist.
