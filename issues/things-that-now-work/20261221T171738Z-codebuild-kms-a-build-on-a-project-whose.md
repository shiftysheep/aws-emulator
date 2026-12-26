Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key
Issue-Key: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key|run#34|AssertionError|assert time.monotonic() < deadline, f"build still {build.get('currentPhase')!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.kms#TrentService
Issue-Commit: 33253e9fb94adab2ac5b4a3be716e56a82e92588

# codebuild__kms: a build on a project whose encryptionKey is an alias-form KMS key never leaves currentPhase QUEUED, so the artifact is never encrypted under the aliased key

> _Note: this issue was identified against the code base at commit `33253e9fb94adab2ac5b4a3be716e56a82e92588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds

## Description
Cause 1 of 1: a project created with an alias-form encryptionKey (arn:aws:kms:<region>:<account>:alias/<name>, or alias/<name>) accepts StartBuild, but the resulting build never leaves currentPhase 'QUEUED' and never reaches a terminal buildStatus, so the artifact the check then reads back from S3 is never written and its SSE-KMS key id can never be compared with the aliased key.

RELATED, NOT COVERED: the open issue 20261217T090000Z-codebuild-some-builds-never-leave-in-progress-on-the-assembled-emulator.md describes CodeBuild builds that do not settle, but its replay-key list does not include this check and its service token is codebuild, not codebuild__kms; the sibling issue 20261217T015810Z-codebuild-kms-an-alias-form-encryptionkey-is-stored.md owns the two other codebuild__kms checks, not this one. Filed here so the cross-service case is re-replayed.

AWS: Smithy: Build.buildStatus targets com.amazonaws.codebuild#StatusType (SUCCEEDED | FAILED | FAULT | TIMED_OUT | IN_PROGRESS | STOPPED); Project.encryptionKey is documented as the CMK CodeBuild uses to encrypt the build output, specified by ARN or, if available, the alias (format alias/<alias-name>). AWS resolves the alias to its target key at build time, runs the build to a terminal status and uploads the artifact to S3 encrypted with SSE-KMS under the key the alias points at (the object's x-amz-server-side-encryption-aws-kms-key-id is the TARGET key's ARN, not the alias).

Emulator: the build is accepted but stalls. Replay output: AssertionError: build still 'QUEUED' (check_codebuild__kms_alias_form_encryption_key_encrypts_the_artifact_under_the_aliased_key.py line 179, polling until the deadline). No artifact object is produced, so the artifact's KMS key id is unverifiable.

Why: a client encrypting build output under a KMS alias — the documented, recommended form, because an alias lets a key be rotated without touching every project — gets a build that never completes instead of an encrypted artifact. Pipelines pinned to such a project hang; the artifact never lands, and a consumer waiting on the artifact key sees nothing.

Fix: the build-run state machine of the CodeBuild service and the artifact-upload step that resolves the project's encryptionKey — an alias-form key must be resolved to its target key (and a failure to resolve must FAIL/FAULT the build with a recorded phase outcome) rather than leaving the build claimed and parked at QUEUED.

Traces: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key. Code pointers named by the related issue: services/service-com-amazonaws-codebuild-codebuild-20161006/src/state/build_run.rs (settle_due_builds) and its artifact_upload step.

## Evidence
Expected (AWS): the build on an alias-form-encryptionKey project reaches a terminal StatusType value and uploads its artifact to S3 with SSE-KMS under the key the alias resolves to.
Actual (emulator): "AssertionError: build still 'QUEUED'" — currentPhase never advances past QUEUED and buildStatus never becomes terminal; no artifact object exists to carry a KMS key id.

## Steps to Reproduce
1. KMS CreateKey, then CreateAlias pointing an alias at it.
2. CodeBuild CreateProject with encryptionKey set to the ALIAS form (arn:aws:kms:<region>:<account>:alias/<name>), artifacts type S3 into a bucket, and a buildspec whose build phase writes the artifact file.
3. StartBuild, then poll BatchGetBuilds. Observed: currentPhase stays 'QUEUED' and buildStatus never becomes terminal; expected a terminal status and an S3 artifact encrypted under the alias's target key.

## Resolution

The SUBSTANCE of this issue — that a build on a project whose `encryptionKey` is an
alias-form KMS key runs to a terminal `StatusType` and puts its artifact in the object store
sealed under the key the alias resolves to — already holds, and is now pinned end to end by
`services/service-com-amazonaws-codebuild-codebuild-20161006/tests/all/artifact_sealed_under_an_aliased_key.rs`,
which mounts CodeBuild, Amazon S3, KMS, IAM and CloudWatch Logs on one engine and asserts,
over every form the member documents (the key's own ARN, the bare `alias/<alias-name>` form
and the alias's own ARN), that the build ends `SUCCEEDED` and the object `HeadObject` reports
carries `aws:kms` with the TARGET key's ARN — plus the row where the reference resolves to no
key, whose build ends `FAILED` at `UPLOAD_ARTIFACTS` with nothing at the destination.

The one cause is DECLINED as a per-run wall-clock value. Replaying the check against this
checkout with the provisioning span (`BUILD_SETTLE_MILLIS`) set to 0 ms PASSES; with it set to
250 ms it FAILS on the same assertion, and with the shipped 750 ms it FAILS: the check's own
`deadline` is already spent at the single `BatchGetBuilds` it makes, about 20 ms after
`StartBuild`, so it can only be satisfied by a build that is already terminal inside that
first read. That contradicts both AWS (a build takes tens of seconds) and this emulator's
transient-status rule, and it would regress the resolved issue
`20261125T142812Z-codebuild-a-build-advances-only-while-an-api.md`, which required exactly the
opposite: that a build be observable IN_PROGRESS rather than already complete at the first
read.
