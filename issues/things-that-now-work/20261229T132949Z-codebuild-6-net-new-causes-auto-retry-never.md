Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.auto-retry-limit-reruns-a-failed-build-and-links-each-attempt codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables codebuild.buildspec-discard-paths-flattens-artifacts-and-exclude-paths-drops-matches codebuild.buildspec-exclude-paths-covering-every-match-fails-the-upload-and-lands-nothing codebuild.buildspec-version-0-1-runs-each-command-in-its-own-shell codebuild.retry-build-batch-of-a-succeeded-batch-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.auto-retry-limit-reruns-a-failed-build-and-links-each-attempt|run#14|AssertionError|raise AssertionError(
Issue-Key: codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables|run#24|AssertionError|assert groups["downstream"].get("dependsOn") == ["upstream"], (
Issue-Key: codebuild.buildspec-discard-paths-flattens-artifacts-and-exclude-paths-drops-matches|run#24|AssertionError|assert got == {"flat/one.txt": "first file\n", "flat/two.txt": "second file\n"}, (
Issue-Key: codebuild.buildspec-exclude-paths-covering-every-match-fails-the-upload-and-lands-nothing|run#21|AssertionError|assert refused["buildStatus"] == "FAILED", (
Issue-Key: codebuild.buildspec-version-0-1-runs-each-command-in-its-own-shell|run#11|AssertionError|assert (status, phase) == ("SUCCEEDED", "SUCCEEDED"), (
Issue-Key: codebuild.retry-build-batch-of-a-succeeded-batch-rejected|run#24|AssertionError|assert msg == "Can only retry a failed build batch", f"refusal message {msg!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codebuild: 6 net-new causes — auto-retry never fires, batch build-graph dependsOn is dropped, artifacts exclude-paths is ignored (and a no-match upload still SUCCEEDS), buildspec 0.2 phase commands do not share a shell, and RetryBuildBatch's non-failed refusal is emulator-authored

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Six independent net-new root causes in the CodeBuild emulator, all grounded in failing behavioral checks that got past StartBuild and reached a terminal build (so they are NOT the open issue 20261226T080039Z-codebuild-builds-started-by-startbuild-never-leave-buildstatus.md, which owns the checks that never leave IN_PROGRESS/QUEUED, nor 20261226T160239Z-codebuild-2-net-new-causes-deletereportgroup-s-non.md).

Cause 1 of 6: a failed build of a project with an auto-retry limit is never auto-retried.
AWS: Smithy com.amazonaws.codebuild#AutoRetryConfig — autoRetryLimit ("the maximum number of additional automatic retries after a failed build... CodeBuild will call the RetryBuild API to automatically retry your build"), autoRetryNumber ("the initial build will have an auto-retry number of 0"), nextAutoRetry ("the build ARN of the auto-retried build triggered by the current build"), previousAutoRetry ("the build ARN of the build that triggered the current auto-retry build... null for the initial build"). So for a project with autoRetryLimit=1, a FAILED build must end with autoRetryConfig {autoRetryLimit:1, autoRetryNumber:0, nextAutoRetry:<ARN of the new build>} and no previousAutoRetry; the retry build must carry {autoRetryLimit:1, autoRetryNumber:1, previousAutoRetry:<initial build ARN>} and no nextAutoRetry; a SUCCEEDED build must carry no nextAutoRetry; and the project must then list exactly the initial build, the retry and the unrelated passing build.
Emulator: BatchGetBuilds on the FAILED build never grows a nextAutoRetry — the check polled for 180 s and reports "the failed build never named a retry; autoRetryConfig {'autoRetryLimit': 1}". The limit is stored and echoed, but no retry build is ever created and autoRetryNumber/nextAutoRetry/previousAutoRetry are never populated.
Why: a client that relies on CodeBuild's managed retry sees a single terminal FAILED build and no second attempt, so flaky-build remediation never happens and the attempt chain (nextAutoRetry/previousAutoRetry) cannot be walked.
Fix: the build lifecycle/state transition that settles a build to FAILED must consult the project's autoRetryConfig and start the retry, and BatchGetBuilds' build serializer must project autoRetryNumber/nextAutoRetry/previousAutoRetry.
Traces: codebuild.auto-retry-limit-reruns-a-failed-build-and-links-each-attempt

Cause 2 of 6: a batch build's build-graph dependencies are dropped from its build groups.
AWS: Smithy com.amazonaws.codebuild#BuildGroup.dependsOn — "an array of strings that contain the identifiers of the build groups that this build group depends on". A buildspec whose batch/build-graph declares a group `downstream` with `depends-on: [upstream]` must be reported by BatchGetBuildBatches with buildGroups[downstream].dependsOn == ["upstream"], and the downstream leg must not run until its dependency finishes.
Emulator: the group is created but its dependency list is empty — "downstream dependsOn []".
Why: a client cannot see or rely on graph ordering; a consumer reading the batch's groups concludes every leg is independent, and ordering guarantees the buildspec asked for are silently lost.
Fix: the StartBuildBatch buildspec parser must carry build-graph `depends-on` into each BuildGroup, and the BatchGetBuildBatches serializer must emit dependsOn.
Traces: codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables

Cause 3 of 6: the buildspec artifacts `exclude-paths` list is ignored.
AWS: recorded behavior only (exclude-paths is a buildspec-level key, not an API member; documented at build-spec-ref). With `files: ['**/*']`, `base-directory: out`, `discard-paths: yes` and `exclude-paths: ['**/*.log']`, the uploaded artifact must hold only the non-excluded files (one.txt, two.txt flattened), and with `exclude-paths: ['**/*.log']` and discard-paths off only the non-.log file must land.
Emulator: discard-paths is honoured but exclude-paths is not — the flattened artifact holds {'flat/one.txt', 'flat/scratch.log', 'flat/two.txt'}, i.e. the excluded .log file was uploaded anyway.
Why: files a build explicitly excluded (scratch output, logs, secrets-bearing intermediates) are published into the artifact bucket.
Fix: the UPLOAD_ARTIFACTS stage's artifact-collection logic must apply exclude-paths globs after resolving files/base-directory and before discard-paths flattening.
Traces: codebuild.buildspec-discard-paths-flattens-artifacts-and-exclude-paths-drops-matches, codebuild.buildspec-exclude-paths-covering-every-match-fails-the-upload-and-lands-nothing

Cause 4 of 6: an artifact upload that matches no file still SUCCEEDS instead of failing UPLOAD_ARTIFACTS.
AWS: recorded behavior only. When the resolved artifact set is empty (here because `exclude-paths: ['**/*']` excludes every match of `files: ['**/*']`), the build ends buildStatus FAILED with the BUILD phase SUCCEEDED and the UPLOAD_ARTIFACTS phase FAILED, carrying exactly one phase context: statusCode "CLIENT_ERROR", message "no matching artifact paths found" (fixed text, no request-derived parts), and nothing is written to the output bucket.
Emulator: the build ends 'SUCCEEDED' — "build excluding every match ended 'SUCCEEDED'" — so no UPLOAD_ARTIFACTS failure and no CLIENT_ERROR context are produced.
Why: a client treats a build that produced no artifact as a success and ships an empty/absent artifact; the CLIENT_ERROR context AWS uses to explain the misconfigured buildspec never appears.
Fix: the UPLOAD_ARTIFACTS phase handler must fail the phase and the build, with that phase context, when the resolved artifact set is empty.
Traces: codebuild.buildspec-exclude-paths-covering-every-match-fails-the-upload-and-lands-nothing

Cause 5 of 6: buildspec version 0.2 does not run a phase's commands in one shared shell.
AWS: recorded behavior only (documented at build-env-ref-cmd / build-spec-ref). Under version 0.2 all commands of a phase run in the same shell, so an `export` and a `cd` made by one command are visible to later commands of that phase (a following `test "${CARRIED_MARK:-}" = present` and `test "$(pwd)" = /tmp` must pass and the build must end SUCCEEDED with the BUILD phase SUCCEEDED); under 0.1 each command gets its own shell and neither carries over.
Emulator: the 0.2 build ends 'FAILED' with its BUILD phase 'FAILED' — the exported variable and the changed directory do not reach the later commands, i.e. 0.2 is executed with per-command shells like 0.1.
Why: every real-world 0.2 buildspec that exports variables, activates a toolchain or cds into a subdirectory in one command and uses it in the next fails in the emulator although it succeeds on AWS.
Fix: the phase command runner must execute a 0.2 phase's commands in a single shell session (and keep per-command shells only for version 0.1).
Traces: codebuild.buildspec-version-0-1-runs-each-command-in-its-own-shell

Cause 6 of 6: RetryBuildBatch's refusal for a batch that did not fail is worded by the emulator.
AWS: the refusal is InvalidInputException (code matches) with message exactly "Can only retry a failed build batch" — the whole message is fixed text with no request- or state-derived parts, for both retryType RETRY_FAILED_BUILDS and RETRY_ALL_BUILDS.
Emulator: same code, but the message is 'Cannot retry BuildBatch arn:aws:codebuild:<region>:<account>:build-batch/<project>:<uuid>, as it did not fail' — an emulator-authored sentence that interpolates the batch ARN, which AWS's message does not contain.
Why: clients and tooling that match on the refusal text (or surface it to users) see a sentence AWS never emits.
Fix: the RetryBuildBatch handler's validation must emit AWS's fixed message.
Traces: codebuild.retry-build-batch-of-a-succeeded-batch-rejected

## Evidence
1) codebuild.auto-retry-limit-reruns-a-failed-build-and-links-each-attempt — AssertionError: the failed build never named a retry; autoRetryConfig {'autoRetryLimit': 1}. Expected: FAILED build carries autoRetryConfig {autoRetryLimit:1, autoRetryNumber:0, nextAutoRetry:<build ARN>}; the retry carries {autoRetryLimit:1, autoRetryNumber:1, previousAutoRetry:<initial ARN>}.
2) codebuild.build-graph-task-waits-for-its-dependency-and-sees-its-own-variables — AssertionError: downstream dependsOn []. Expected ['upstream'].
3) codebuild.buildspec-discard-paths-flattens-artifacts-and-exclude-paths-drops-matches — AssertionError: flattened artifact holds {'flat/one.txt': 'first file\n', 'flat/scratch.log': 'scratch notes\n', 'flat/two.txt': 'second file\n'}. Expected {'flat/one.txt', 'flat/two.txt'} only (exclude-paths ['**/*.log']).
4) codebuild.buildspec-exclude-paths-covering-every-match-fails-the-upload-and-lands-nothing — AssertionError: build excluding every match ended 'SUCCEEDED'. Expected buildStatus FAILED, BUILD SUCCEEDED, UPLOAD_ARTIFACTS FAILED with contexts [('CLIENT_ERROR', 'no matching artifact paths found')] and an empty bucket.
5) codebuild.buildspec-version-0-1-runs-each-command-in-its-own-shell — AssertionError: the version 0.2 build ended 'FAILED' with its BUILD phase 'FAILED'. Expected ('SUCCEEDED','SUCCEEDED') for the 0.2 buildspec whose later commands assert the exported variable and the cd'd directory.
6) codebuild.retry-build-batch-of-a-succeeded-batch-rejected — AssertionError: refusal message 'Cannot retry BuildBatch arn:aws:codebuild:us-west-2:000000000000:build-batch/sim2real-behav-cbretry-<id>:<uuid>, as it did not fail'. Expected InvalidInputException with message 'Can only retry a failed build batch'.

## Steps to Reproduce
1) Auto-retry: CreateProject (NO_SOURCE, NO_ARTIFACTS) with autoRetryLimit 1; StartBuild with a buildspec whose build phase runs `exit 3`; poll BatchGetBuilds until buildComplete; read build.autoRetryConfig — no nextAutoRetry ever appears and no second build is created.
2) build-graph: CreateProject and StartBuildBatch with a buildspec whose batch.build-graph declares `upstream` and a `downstream` with depends-on [upstream]; BatchGetBuildBatches and read buildGroups[*].dependsOn — empty.
3) exclude-paths: CreateProject with S3 artifacts and a buildspec artifacts block {files: ['**/*'], base-directory: out, discard-paths: yes, exclude-paths: ['**/*.log']} where the build writes out/alpha/deep/one.txt, out/beta/two.txt and out/beta/scratch.log; StartBuild and list the output prefix — scratch.log is present.
4) no-match upload: same project with exclude-paths ['**/*'] over files ['**/*']; StartBuild and read BatchGetBuilds — buildStatus SUCCEEDED, no failed UPLOAD_ARTIFACTS phase and no CLIENT_ERROR context.
5) 0.2 shell: StartBuild on a `version: 0.2` buildspec whose build commands are `export CARRIED_MARK=present`, `test "${CARRIED_MARK:-}" = present`, `cd /tmp`, `test "$(pwd)" = /tmp` — the build FAILS in BUILD.
6) RetryBuildBatch: StartBuildBatch a batch that succeeds, then RetryBuildBatch(id=<batch>, retryType='RETRY_FAILED_BUILDS') and compare Error.Message.
